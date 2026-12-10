# Plan 016-file-operations

Spec: [016-file-operations-spec.md](016-file-operations-spec.md).
Status: Phases 01–06 complete (implement-spec, 2026-12-09); Phase 07 is the developer's. Runs after [015 groundwork](015-groundwork-spec.md); the
TUI module paths below follow 015's split of `App`. Renumbered from 015 on
2026-12-06.

## Run rules

Phases 01–06 run one at a time, each in a fresh subagent; Phase 07 is the
developer's. Every agent phase follows these rules.

- Pass every check in `AGENTS.md`, including the Windows cross-build and
  `cargo audit`, before marking a phase complete.
- The only new dependency is `trash`, added in Phase 01. It and every crate it
  pulls in carry a license allowed by the 014 spec's dependency rule. The
  recovery lock uses `std::fs::File::try_lock`; SHA-256 uses the workspace's
  `sha2`. Stop and report if a dependency fails a check.
- Tests never touch the user's own daemon, client directories or Trash. Trash
  sits behind one platform seam; tests use a Trash inside the test's temporary
  directory, or a seam that reports it unavailable. Tests of the real platform
  Trash run only when `SCRYNE_TEST_REAL_TRASH=1`, which CI sets on its
  disposable Linux, macOS and Windows runners.
- A check that a test can make is a test, run by `cargo test --workspace` on
  all three CI runners, not a developer observation (`AGENTS.md`).
- In-process daemon tests extend `app/crates/scryned/tests/files.rs`. Tests
  that run `scry` or `scry tui` go in the integration-test crate
  `app/integration-tests/` (015): CLI tests in `tests/cli.rs` with its
  `World` and daemons; TUI tests end to end in `tests/tui.rs` with the
  terminal driver (`Sandbox`, `Tty`), model tests with `TestBackend`; each
  new dialog gets a review capture in `captures/`.
- Each phase ends with an Evidence block under its heading: modules added or
  changed, tests added, check results, deviations and any developer observations
  added to Phase 07.
- A developer observation is never marked passed by an agent and never stops the run.

## Phase 01 - Daemon mkdir, rename and delete

Goal: `scryned` creates folders, renames and moves within one filesystem, and deletes to Trash or permanently, with replace.

### Tasks
- [x] Protocol types in `scryne-protocol/src/methods.rs` for `file.mkdir`,
      `file.rename` and `file.delete`, with `replace` and `permanent`; replace
      the reserved row in `docs/scryned-protocol.md` with their schemas.
- [x] Platform seam for Trash (`trash` crate; macOS through `NSFileManager`, not
      Finder) and for rename with no-replace semantics, returning a distinct
      cross-device result.
- [x] `file.mkdir`, `file.rename` and `file.delete` as mutations through
      `ops.rs`: root containment, links as links, conflicts, `replace` through
      Trash, case-only rename, `expectedRevision` checks.
- [x] A rename that reports cross-device fails `unsupported` until Phase 02.
- [x] Watches report `renamed` with `to` for these operations.
- [x] 015 debt T2: `live_cwd` skips a report that repeats the last one, so the
      blocking `canonicalize` in `terminals/session.rs` runs only when the
      folder changes and a stale mount cannot stall the session at every
      prompt.
- [x] 015 debt T3: `docs/scryned-protocol.md` says `liveCwd` is null outside
      every root, and that a report from another host leaves the old value.

### Acceptance criteria
- A test sends the same folder report twice and finds one `canonicalize`;
  T2 and T3 are ticked in the 015 final review's debt register.
- Tests cover each method's success, conflict, replace, case-only rename,
  changed revision, outside root, link source, unavailable Trash with and
  without `permanent`, operation lookup after a dropped reply, and the watch
  events produced.
- With `SCRYNE_TEST_REAL_TRASH=1`, a delete reaches the platform's real Trash
  on Linux (no desktop session), macOS and Windows, and a case-only rename
  works on the macOS and Windows runners' case-insensitive volumes; CI sets it.

### Developer observations (Phase 07)
- Delete to Trash on macOS over SSH; the item appears in the Trash. Not
  automated: CI has no SSH session into a signed-in Mac.

### Out of scope
- Copy, cross-filesystem rename, client and TUI.

### Risks / blockers
- `trash` on Linux must use `$topdir/.Trash-$uid` for roots on other mounts;
  confirm, or implement the freedesktop layout in the seam.
- A case-insensitive volume is not available in Linux tests; test the case rule
  through `platform::case_sensitive`.

### Notes
- `files/save.rs` holds the writer lock, link and conflict patterns to reuse.

### Evidence

Implemented 2026-12-09 (implement-spec, Phase 01 subagent).

- Modules added or changed:
  - `scryne-protocol/src/methods.rs`: `FileMkdir`/`MadeDirectory`,
    `FileRename`/`Renamed` (`expectedRevision?`, `replace?`,
    `replaceRevision?`, refused without `replace: true`),
    `FileDelete`/`Deleted` (`permanent?`), and their effect enums; 71 methods.
  - `docs/scryned-protocol.md`: the reserved row replaced by the three
    schemas, a section on their rules (roots, links, revisions, conflicts,
    replace through Trash, case-only rename, cross-filesystem `unsupported`,
    Trash per platform), `renamed` for daemon renames, draining; T3 on the
    `session` row.
  - `scryned/src/platform/{mod.rs,unix/fs.rs,windows/fs.rs}`: `rename_new`
    (Linux `renameat2(RENAME_NOREPLACE)`, macOS `renamex_np(RENAME_EXCL)`,
    Windows `MoveFileExW` without replace; `CrossesDevices` is distinct),
    `rename_case`, `trash` (the `trash` crate on its own thread; macOS through
    `NSFileManager`), `remove` (links as links); all on the `Disk` seam.
  - `scryned/src/files/entries.rs` (new): `mkdir`, `rename`, `delete`, the
    writer locks in key order, revision checks (stamps for a minted
    revision), Trash and unknown-outcome rules, and the rename log watches
    follow. `files/watch.rs`: `renamed` with `to` and `nativeId` when the
    entry's identity is found at the renamed path. `files/calls.rs`,
    `server/dispatch.rs`: the three mutations, refused while draining.
    `files/observe.rs`: `opened` and `conflict_now` visible to `entries`.
  - `scryned/src/terminals/session.rs`: T2, a repeated directory report is
    not resolved again.
  - `scryned/Cargo.toml`: `trash = "5.4"` (MIT; its new transitive crates
    `jiff*`, `urlencoding`, `windows*`, `portable-atomic-util` pass
    `cargo deny check licenses`; `cargo audit` shows no new warning).
  - `.github/workflows/ci.yml`: `SCRYNE_TEST_REAL_TRASH: "1"` on the
    Linux, macOS and Windows `verify` runners.
- Tests added: `scryned/tests/files.rs`:
  `mkdir_creates_missing_folders_and_an_existing_one_is_unchanged`,
  `rename_needs_the_revision_of_a_file_and_never_replaces`,
  `replace_sends_the_checked_destination_to_trash_first`,
  `a_case_only_rename_changes_only_the_spelling` (through
  `platform::case_sensitive` on the test disk),
  `a_case_only_rename_works_on_this_volume` (case-insensitive volumes on the
  macOS and Windows runners; runs everywhere, needs no variable),
  `delete_goes_to_trash_or_permanently`,
  `without_a_trash_delete_and_replace_are_unsupported_and_permanent_still_works`,
  `an_effect_without_proof_is_unknown_and_found_after_a_dropped_reply`,
  `a_rename_across_filesystems_is_unsupported_for_now`,
  `locations_outside_every_root_are_refused`,
  `a_link_moves_and_goes_as_a_link` (Unix),
  `watches_follow_a_rename_and_report_a_delete`,
  `the_real_trash_takes_a_deleted_file` (only with `SCRYNE_TEST_REAL_TRASH=1`;
  finds the item in the platform Trash and purges it).
  `scryned/tests/terminals.rs`: `a_repeated_directory_report_is_resolved_once`
  (fails with two resolves when the fix is removed).
  `scryned/tests/availability.rs`: the drain test also refuses the three
  methods. Unit tests: `methods::file_entry_mutations_take_replace_and_permanent`,
  `unix::fs::rename_new_never_replaces_and_moves_links_as_links`, the Windows
  `fs` test extended to `rename_new`, `rename_case` and `remove`, and
  `watch::changes_between_looks` extended to `renamed`.
- Test count (`cargo test --workspace`, Linux): 632 before, 648 after, all
  passing. The real-Trash test was also run once locally against a Trash in
  the session's scratch directory (`TMPDIR` and `XDG_DATA_HOME` there).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace --all-targets`
  pass; `cargo test --workspace` pass (648); both wasm32 builds pass; Windows
  cross clippy and build pass; `cargo audit` pass (the 11 existing allowed
  warnings, none new); `cargo deny check licenses` pass.
- Deviations: `replace` carries the destination's revision as a separate
  `replaceRevision` field. A rename that crosses filesystems after a
  `replace` already sent the destination to Trash fails `unsupported` with
  disposition `partial` (Phase 02 removes the case). A filesystem that
  refuses no-replace renames (`EINVAL`/`ENOTSUP`) fails `unsupported`, as
  create-if-absent saves do. Risk confirmed: `trash` 5.4 uses
  `$topdir/.Trash-$uid` (falling back to the home Trash) for other mounts.
- For Phase 03: CLI tests that run the real `scryned` will reach the platform
  Trash through it; they need a daemon-side test seam (on Linux
  `XDG_DATA_HOME` alone is not enough when the temp dir is another mount).
  Done in Phase 03: `SCRYNED_TEST_TRASH_DIR`.
- Developer observations added to Phase 07: none beyond the one listed above.

## Phase 02 - Daemon copy and cross-filesystem move

Goal: `file.copy` copies files and folders as a cancellable job, and `file.rename` moves across filesystems.

### Tasks
- [x] `file.copy` protocol type and schema row.
- [x] One recursive copy engine: progress, cancellation, links copied as links,
      partial destination removed on cancel or failure.
- [x] `file.copy` with conflict and `replace` rules.
- [x] Cross-device `file.rename`: copy, verify, then delete the source
      permanently; a failure removes the partial destination and keeps the source.

### Acceptance criteria
- Tests cover file and folder copy, cancellation mid-copy, failure cleanup,
  replace, progress, and a cross-device move forced through the platform seam;
  a real tmpfs root is used as well when the host has one.

### Out of scope
- Moves between workspaces.

### Risks / blockers
- A source changing during a folder copy; the job reports what it copied and
  checks each file's revision as it reads it.

### Developer observations (Phase 07)
- Move a folder between two volumes on Windows (such as a USB drive) and on
  macOS (an external disk); it arrives whole and the source is gone. Not
  automated: the CI runners have one volume, and only Linux tests a real
  second filesystem (tmpfs).

### Evidence

Implemented 2026-12-09 (implement-spec, Phase 02 subagent).

- Modules added or changed:
  - `scryne-protocol/src/methods.rs`: `FileCopy` (the rename fields) and
    `Copied {location, replaced, skipped}`; `file.copy` and `file.rename`
    are jobs (deadline up to `jobDeadlineMaxMs`); 72 methods.
  - `scryned/src/ops.rs`: `Control::progress`; `operation.get` reports a
    running job's latest progress and the terminal record keeps the last.
  - `scryned/src/files/copy.rs` (new): the one copy engine. Walks the source
    without following links, copies into a hidden staged entry beside the
    destination (folders, files written as read and hashed, links as links,
    other entries skipped and listed), stamps each file before and after
    reading it, reports progress in KiB, checks for a stop at every entry
    and every read, removes the staged entry on stop or failure. A move
    also keeps modification times, re-reads each copy to compare SHA-256,
    and re-walks the source to check it is exactly what was copied.
  - `scryned/src/files/entries.rs`: `file.copy` (conflict, `replace` through
    Trash just before publication, revision checks before and after the
    copy); `file.rename` across filesystems through the engine, the copy
    published before an existing destination goes to Trash when the
    filesystem reports the crossing first, the source deleted permanently
    last; the Phase 01 `unsupported`/`partial` case is gone. `Moves` records
    copies so watches follow them by name.
  - `scryned/src/files/{watch.rs,calls.rs,mod.rs}`, `server/dispatch.rs`:
    following copied moves, the `file.copy` call, refused while draining.
  - `scryned/src/platform/{mod.rs,unix/fs.rs,windows/fs.rs}`: `write_new`,
    `copy_link` (Windows: file or folder link) and `folder_permissions`;
    `write_new` and `copy_link` on the `Disk` seam.
  - `docs/scryned-protocol.md`: the `file.copy` row, both methods as jobs,
    the copy and cross-filesystem rules, progress units, watches after a
    copied move.
- Tests added: `scryned/tests/files.rs`:
  `copy_copies_a_file_and_a_folder_with_what_it_holds`,
  `copy_with_replace_sends_the_checked_destination_to_trash_first`,
  `a_copy_reports_progress_and_a_cancel_removes_what_it_copied`,
  `a_failed_copy_removes_what_it_copied` (write failure, a file changing
  while read, unknown publication),
  `entries_that_are_not_files_folders_or_links_are_skipped_and_never_moved_across`
  (Unix),
  `a_rename_across_filesystems_copies_then_deletes_the_source` (forced
  through the seam; times, permissions, links, watch follows),
  `a_move_across_filesystems_replaces_through_trash` (both orders the
  platform may report; replaces Phase 01's
  `a_rename_across_filesystems_is_unsupported_for_now`),
  `a_failed_move_across_filesystems_keeps_the_source` (write failure,
  source changed before publication, source deletion failing: `partial`),
  `a_rename_to_a_tmpfs_root_moves_across_filesystems` (Linux, `/dev/shm`
  when it is another device; returns early otherwise; ran here).
  `scryned/tests/availability.rs`: draining also refuses `file.copy`.
  Unit: `ops::a_running_job_reports_progress_and_its_record_keeps_the_last`;
  `methods::file_entry_mutations_take_replace_and_permanent` extended to
  `file.copy`.
- Test count (`cargo test --workspace`, Linux): 648 before, 657 after, all
  passing; `files` run five times in a row without a failure.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace --all-targets`
  pass; `cargo test --workspace` pass (657); both wasm32 builds pass; Windows
  cross clippy and build pass; `cargo audit` pass (the 11 existing allowed
  warnings, none new); `cargo deny check licenses` pass. No new dependency.
- Deviations: `file.rename` became a job like `file.copy`, so a long move
  across filesystems can take a job deadline and shows progress (TUI 6).
  Progress counts kibibytes, rounded up, as `Progress` counts are `u32`.
  A move across filesystems whose source holds an entry that is not a
  file, folder or link fails `unsupported` and keeps the source (the
  between-workspaces rule 4 in the daemon). Source deletion that fails
  after publication is `failed` with disposition `partial`. A copy does
  not keep modification times (as `cp`); a move does (as `mv`). Windows
  folders do not take the source's read-only attribute.
- Developer observations added to Phase 07: the cross-volume move above.

## Phase 03 - Client core and CLI

Goal: `scry mkdir`, `mv`, `cp` and `rm` work within and between workspaces, and `scry edit` keeps resumable copies.

### Tasks
- [x] Client calls for the four methods with pending-operation records
      (`scryne-client/src/pending.rs`).
- [x] A transfer module in `scry` shared by CLI and TUI: read, `file.mkdir`,
      create-if-absent saves, SHA-256 check, permanent source delete for a move,
      skipped non-file entries, temporary storage, conflict and replace.
- [x] Subcommands with into-folder TO, trailing-`/` refusal, `cp -r` accepted,
      `--replace`, `--to-connection`, `--rev`, `--permanent`, exit codes 0–3.
- [x] `scry edit`: record workspace, path and revision beside each copy; no path
      lists kept copies; `--resume ID` saves one.
- [x] (From Phase 01's evidence) A daemon a test starts uses a Trash folder
      in the test's world, never the user's Trash.

### Acceptance criteria
- CLI tests run each subcommand against a temporary daemon, including into-folder,
  refusal, `--replace`, unknown outcome, and listing and resuming a kept copy.
- Folder copy and move between two temporary daemons, with an interrupted
  transfer leaving the source.

### Out of scope
- TUI.

### Evidence

Implemented 2026-12-09 (implement-spec, Phase 03 subagent).

- Modules added or changed:
  - `scryne-client/src/pending.rs`: `EntryCall` (`file.mkdir`, `file.rename`,
    `file.copy`, `file.delete`): its pending record (method and whole
    parameters), `prepare`, `settle` and `judge` into `EntryOutcome` (done
    with the typed result, conflict with the `location`/`kind`/`revision`
    details, failed with `partial`, unknown, running).
    `scryne-client/src/files.rs`: `LightSave::prepare_unkept`, a save record
    without submitted bytes, for transfers (the source still holds them).
  - `scry/src/transfer.rs` (new, for the CLI and Phase 04's TUI): `End` (a
    `Session`, workspace and pending store, so the TUI's sessions fit),
    `Watch` (progress with stop, notices), `kind_of`, `is_folder`, `entry`
    (record, send, judge any entry call), `outcome_error`, and `transfer`:
    walk the source (links and other entries skipped and listed), conflict
    or `replace` through `file.delete` first, `file.mkdir` per folder, each
    file stat-read-downloaded, kept in `<client state>/transfers/<ID>/`,
    re-hashed, created with a create-if-absent save and its arrived SHA-256
    compared; a move re-walks the source, checks every revision, then
    `file.delete` with `permanent: true`. `Stop::Exists` or
    `Stop::Interrupted { arrived }`.
  - `scry/src/entries.rs` (new): `scry mkdir`, `mv`, `cp`, `rm`. Into-folder
    TO, trailing separator refused, case-only rename kept a rename, `--rev`
    a file's only (usage otherwise), `--replace` with the destination's
    observed `replaceRevision`, `--to-connection` (the same workspace runs
    within it), jobs at the daemon's `jobDeadlineMaxMs`.
  - `scry/src/files.rs`: reads, uploads and the light save as functions of a
    `Session` and any pending store; `scry edit` keeps each copy in
    `edits/<ID>/` with `edits/<ID>.json` (workspace, location, path,
    revision, time) and forgets it once saved; `scry edit` lists them,
    `--resume ID` saves one. `scry/src/run.rs`: `ask`. `scry/src/main.rs`:
    the four subcommands, `Edit { path?, --resume }`.
  - Trash seam: `scryned/src/paths.rs` `Paths::test_trash` from
    `SCRYNED_TEST_TRASH_DIR`; `scryned/src/platform/mod.rs` `FolderTrash`;
    `scryned/src/daemon.rs` starts with it when set. `integration-tests`
    `World` sets it for every daemon (in process, child, detached, sandbox)
    and `World::trash()`; `sshd::session_env` passes it. Documented in
    `docs/scryned-protocol.md` beside the other `SCRYNED_*` overrides and in
    `docs/platform-testing.md`.
- Tests added: `scryne-client`: `pending::an_entry_call_is_recorded_whole_and_settled_by_its_outcome`,
  `pending::entry_outcomes_tell_conflicts_failures_and_unknowns_apart`,
  `files::a_transfer_save_records_no_bytes`. `scryned`:
  `platform::a_test_trash_takes_entries_under_their_names_and_never_replaces`;
  `paths` test extended. `scry`: `transfer::a_location_below_another_keeps_its_root_and_workspace`,
  `entries::a_trailing_separator_names_a_folder`,
  `entries::only_another_spelling_in_the_same_folder_is_a_case_rename`,
  `entries::a_root_keeps_its_folder_name`. `integration-tests/tests/cli.rs`:
  `mkdir_mv_cp_and_rm_within_a_workspace` (into-folder, refusal, rename,
  stale `--rev`, `cp` with and without `-r`, existing destination exit 1
  naming it, `--replace` into the world's Trash, `rm` to Trash and
  `--permanent`), `an_entry_change_whose_reply_is_lost_is_an_unknown_outcome`
  (the fake daemon now serves a root; exit 3, operation ID, pending
  record), `kept_edit_copies_are_listed_and_resumed` (list, resume,
  conflict keeps it, unknown ID, usage),
  `folders_copy_and_move_between_two_workspaces` (two in-process daemons:
  folder copy into a folder, exists, `--replace` into the other host's
  Trash, folder and file moves, stale `--rev`, an interrupted move leaving
  the source and listing what arrived, a skipped link keeping the source on
  Unix).
- Test count (`cargo test --workspace`, Linux): 657 before, 669 after, all
  passing.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace --all-targets`
  pass; `cargo test --workspace` pass (669); both wasm32 builds pass; Windows
  cross clippy pass after one repair (`large_futures` on `scry edit`, fixed
  with `Box::pin`) and build pass; `cargo audit` pass (the 11 existing
  allowed warnings, none new); `cargo deny check licenses` pass. No new
  dependency.
- Deviations: an interrupted transfer exits 1 although files arrived; it
  prints `arrived` lines and says the source is untouched. A move between
  workspaces that skipped entries copies, keeps its source and exits 1.
  Between workspaces a source that is itself a link is refused, and links
  inside are skipped (spec rule 4); within one workspace the daemon copies
  links as links. With `--replace` the destination goes to Trash before
  anything is sent, as the spec says, so an interrupted replacing transfer
  leaves the old entry in Trash. `file.mkdir` creates a folder
  destination's missing parents; a file needs its folder. `--resume` needs
  a profile of the copy's workspace (current or `--connection`).
- Risk: a transfer polls one connection at a time; a single file taking
  over 30 seconds to read or write could let the other daemon close its
  idle connection, which stops the transfer (source untouched).
- Developer observations added to Phase 07: none.

## Phase 04 - TUI file commands

Goal: every file and folder operation is available in `scry tui`.

### Tasks
- [x] New folder, Rename, Move to…, Copy to…, Duplicate and Move to Trash in the
      navigator context menu, palette and menus (`tui/commands.rs`, `tui/menus.rs`).
- [x] New file creates missing folders (`tui/newfile.rs`).
- [x] One dialog per command; a location browser stepping workspace, project,
      then folder, as one component that 020's Save as reuses.
- [x] Trash confirmation; Delete permanently with a second confirmation.
- [x] Conflict dialog with Replace or another name.
- [x] Open documents follow renames; deleted ones show Deleted on host with Save
      and restore.
- [x] Progress and cancel for copies, moves and transfers.
- [x] From 014's observations (015 Phase 08), end to end: New file with new
      folders, a `..` refusal, and the create conflict and its Review.
- [x] Trash and the destination collision replace their scripted
      scenarios (Phase 05: backup failure); the scripted ones left still say
      so and write nothing.

### Acceptance criteria
- Tests cover each dialog, conflict and Replace, document following, Deleted on
  host, and progress with cancel.
- The commands run against a second temporary daemon, as the sandbox's second
  workspace would.

### Out of scope
- Draft recovery.

### Evidence

Implemented 2026-12-09 (implement-spec, Phase 04 subagent).

- Modules added or changed:
  - `scry/src/tui/jobs.rs` (new): file operations off the connection
    workers. `Jobs` opens a session of its own per workspace from a cloned
    `Dialer` (`link::endpoint` now `pub(super)`), records each change in the
    client's pending store (`save::Store`, now a `PendingStore`), and runs
    `Work::{Mkdir, Delete, Within, Transfer}` through Phase 03's
    `transfer::entry` and `transfer::transfer`, observing the source's and a
    replaced destination's revisions first. `News::{Progress, Notice,
    Ended(Outcome)}` arrive as `Update::Job`. `Effect::File` starts one;
    `tui::start` returns the workers and `Jobs` (`connect` kept).
  - `scry/src/native.rs`: `Session::call_beside` (a `Beside` callback each
    tick and for its own replies); `transfer::Watch::beside` uses it so a
    within-workspace copy or move polls `operation.get` for progress and
    sends `operation.cancel` once stopped. `transfer::STOPPED`.
    `run::Error` has `Display`.
  - `scry/src/tui/location.rs` (new): the location browser, workspace ›
    project › folder of its Files tree, folders only from the shared
    listings (`browse::list_folder` lists the browser's folder); knows only
    the verb of its "here" row, for 020's Save as.
  - `scry/src/tui/entries.rs` (new): New folder, Rename, Move to…, Copy
    to…, Duplicate, Move to Trash dialogs (`Overlay::Entry`), conflict
    (Replace or Another name), no Trash → Delete permanently → second
    confirmation naming the item, `Overlay::Progress` with Cancel, job news,
    documents following (`follow`, tabs, presentation and placement) and
    Deleted on host (`mark_deleted`).
  - `commands.rs`: seven commands (`file.new-folder`, `file.rename`,
    `file.move-to`, `file.copy-to`, `file.duplicate`, `file.trash`,
    `file.operations`), `Needs::Entry`, context menus; menus and palette
    come from the registry. `actions.rs`, `app.rs` (`jobs`, `queued`),
    `app/keys.rs`, `app/mouse.rs`, `app/connection.rs`, `screen.rs`,
    `mod.rs` wired.
  - `fetch.rs`: watch news `Renamed(to)` and `Deleted`. `docview.rs`: they
    follow or mark the document; a deleted one is neither watched nor read
    and its status says `Deleted on host · Save (Ctrl+S) restores it`.
    `document.rs`: `deleted`, `folder`. `editing.rs`: Save restores
    (create-if-absent, its folder made again), `Restored` notice.
  - `newfile.rs`, `save.rs`: missing folders in a new file's name open the
    draft; its first save sends `SaveRequest.folder`, made by `file.mkdir`
    before the create.
  - `scripted.rs`: the Save-as collision and scratch Trash scenarios
    removed; three remain, still labeled and writing nothing.
    `docs/tui-walkthrough.md` sections 6.4 and 7 updated to match.
- Tests added: `tui::location::tests::it_steps_through_workspace_project_and_folder_and_chooses_the_folder_shown`;
  `tui::entries::tests::{files_and_folders_offer_the_file_commands_and_a_root_is_not_renamed,
  new_folder_asks_for_a_name_and_makes_missing_folders,
  rename_runs_a_job_and_open_documents_follow_it,
  move_to_chooses_a_folder_in_the_browser_and_a_conflict_offers_replace_or_another_name,
  a_folder_chosen_in_another_workspace_is_a_transfer,
  trash_confirms_and_no_trash_asks_twice_before_deleting_permanently,
  watch_news_of_a_rename_or_delete_follows_or_marks_the_document,
  a_copy_shows_progress_and_cancel_stops_it,
  duplicate_suggests_a_copy_name_beside_it}`;
  `integration-tests/tests/tui.rs`:
  `file_commands_run_against_two_daemons_and_open_documents_follow` (alpha
  local, beta pinned WSS: rename with the open document following, Move to…
  conflict and Replace into the test Trash, Copy to… beta, a cancelled
  transfer stopping with the source untouched, Move to Trash then Deleted on
  host and Save restoring, New folder with a missing parent) and
  `new_file_here_makes_new_folders_refuses_dotdot_and_reviews_a_create_conflict`
  (the built `scry tui` in the sandbox). Changed:
  `browse::tests::new_file_here_checks_the_name_and_folder_then_creates_on_the_first_save`,
  `unchanged_files_open_from_files_and_find_file_and_new_file_here_creates_once`
  (missing folders now made, `..` refused, Review of the create conflict),
  `editing::tests::scripted_dialogs_are_labeled_and_never_produce_an_effect`.
  Capture `14-file-commands` (file context menu, Rename, conflict, Move to…
  and its roots level, Move to Trash, New folder).
- Test count (`cargo test --workspace`, Linux): 669 before, 682 after, all
  passing.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace --all-targets`
  pass; `cargo test --workspace` pass (682); both wasm32 builds pass;
  Windows cross clippy and build pass; `cargo audit` pass (the 11 existing
  allowed warnings, none new); `cargo deny check licenses` pass. No new
  dependency.
- Deviations: the no-Trash and Delete permanently dialogs and the progress
  dialog have no review capture (the sandbox's test Trash always works and
  its copies end before a capture settles); TestBackend tests draw and
  check them. A within-workspace copy's or move's progress and cancel
  (`operation.get`, `operation.cancel` beside the call) are tested in the
  model only; against daemons the cancel test stops a transfer, whose stop
  is deterministic. Rename takes a name only; a name with folders is
  refused toward Move to…. A project root is not renamed, moved or trashed
  here.
- Risk: a job and its workspace's worker share `pending.json` by
  read-modify-write, as the CLI and TUI already do.
- Developer observations added to Phase 07: none.

## Phase 05 - Draft recovery

Goal: Editing drafts in `scry tui` survive a crash or quit and are restored on launch.

### Tasks
- [x] Recovery store in the client state directory: per-document records,
      atomic commits, 1 GiB budget, single-instance lock.
- [x] A record may have no location, holding a name and project instead and no
      base or revision, so 020's scratches need no format change.
- [x] Checkpoints at least every two seconds, at state transitions and on
      shutdown, driven by an injectable clock.
- [x] Restore on launch, connected or not; reconcile through Review.
- [x] Release on confirmed save of the current generation or Discard.
- [x] Recovery impaired with Save and export; read-only second instance.

### Acceptance criteria
- Tests cover checkpoint timing, restore, release, budget, write failure and the lock,
  and a record with no location surviving a restart.
- A test kills `scry tui` mid-edit, restarts it and finds the draft restored.
- A second `scry tui` against the same client directory opens documents
  read-only and says why.

### Risks / blockers
- The kill test can run `scry tui` in the terminal driver (015) rather than
  add a hold to scripted mode.

### Evidence

Implemented 2026-12-09 (implement-spec, Phase 05 subagent).

- Modules added or changed:
  - `scry/src/tui/recovery.rs` (new): `Record` (workspace name and ID,
    `Place::File { path, location, home }` or `Place::Unsaved { name,
    project }` with no base, separator, `utf-8`, base version and bytes,
    draft and generation, new file and folder, deleted, pending save), one
    file per record (`recovery/records/<ID>.record`: a JSON header line,
    then base, draft and pending bytes) written by
    `scryned::platform::write_private` (private temporary file, renamed);
    `Store` (`recovery/lock` held with `File::try_lock`, dead runs' `.tmp`
    files cleared, damaged records named and kept, 1 GiB `BUDGET` counting
    the write's temporary copy); `Recovery` (modes Held, Busy, Failed, Off;
    committed fingerprints, first uncommitted change, impaired records);
    `App::open_recovery` (restore), `App::checkpoint` (transitions at once,
    typing `PERIOD` = 1 s after its first uncommitted change, `flush` on
    quit, on the model's clock), `discard_draft`, `export_draft`.
  - `document.rs`: `recovery`, `restored`, `discarded`, `read_only`,
    `scratch` (`Scratch { name, project }`); `editable` refuses read only.
  - `mod.rs`: the store opened at launch (a snapshot restores and writes
    nothing); the event loop checkpoints each pass, flushes on Quit and
    when input ends. `app.rs`: `recovery`, `wake_at` includes its due time.
  - `docview.rs`: new documents read only in a second instance; a draft
    with no location is never located; header `restored from the last
    run`, `Recovery impaired · Save or Export draft`, `no file yet`.
  - `editing.rs`: Quit asks only when drafts would be lost (says why);
    Discard as the last view closes releases the record; Save of a draft
    with no location explains; Review's button is `Keep my draft`.
    `commands.rs`, `actions.rs`: Export draft (`file.export-draft`, Ctrl+K
    f p). `newfile.rs`: refused in a read-only instance.
  - `integration-tests`: `Sandbox::{draft_records, wait_for_draft, crash}`
    (`scry end --force` on the host); capture step `restart "TEXT"`
    (`captures/README.md`).
  - `docs/client-editing.md`: "The TUI's recovery store".
    `docs/tui-walkthrough.md`: `Keep my draft`.
- Tests added: `tui::recovery::tests::{records_round_trip_through_their_file_and_a_damaged_one_is_refused,
  typing_is_checkpointed_every_period_and_transitions_at_once,
  an_older_generations_save_keeps_the_record_and_quitting_flushes,
  a_restored_draft_opens_in_editing_and_reconciles_through_review,
  a_draft_is_restored_offline_and_its_pending_save_is_looked_up_once_connected,
  discard_releases_the_record_and_nothing_else_does,
  a_full_budget_or_a_failed_write_keeps_the_last_checkpoint_and_says_recovery_is_impaired,
  one_instance_holds_the_store_and_another_opens_documents_read_only,
  a_record_with_no_location_is_kept_and_restored_without_review,
  a_damaged_record_is_reported_and_kept}`; `integration-tests/tests/tui.rs`:
  `a_killed_tui_restores_its_draft_and_a_second_one_opens_documents_read_only`
  (committed while typing; a `--snapshot` second instance says it is read
  only and its README.md is; `SIGKILL`/job kill; restart restores in
  Editing draft, file untouched; Save writes it and the record goes);
  capture `15-draft-recovery` (`draft_recovery`). Changed: the capture
  parser tests (`restart`), the help-scroll test (one more command), the
  Review label assertion.
- Test count (`cargo test --workspace`, Linux): 682 before, 694 after, all
  passing; the kill test run three times without a failure.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace --all-targets`
  pass; `cargo test --workspace` pass (694); both wasm32 builds pass;
  Windows cross clippy and build pass; `cargo audit` pass (the 11 existing
  allowed warnings, none new); `cargo deny check licenses` pass. No new
  dependency.
- Deviations: Take server text in Review releases the record, as an
  explicit discard of the draft (the document follows the file again).
  Typing commits one second after its first uncommitted change (half the
  two-second bound). Export draft copies the text (clipboard, OSC 52 or
  the copy dialog); it writes no file. Quit no longer asks while drafts are
  kept. Restore opens no dialog: a changed file shows `File changed on
  server · Review changes`, and Save conflicts into Review. Of two records
  for one document the newest is restored and the older stays kept. A
  restored file is located again from its path. Not done: deletion-recovery
  records for a Following file document, and reporting a slow commit past
  its deadline as impaired (both documented). Recovery impaired and the
  read-only second instance have no review capture (a capture cannot make
  the store fail or run two instances); TestBackend tests and the
  integration test draw and check them.
- Developer observations added to Phase 07: none.

## Phase 06 - Walkthrough

Goal: `docs/tui-walkthrough.md` covers each operation and crash recovery.

### Tasks
- [x] A scenario per operation, one for a move between workspaces, one for crash
      recovery, and CLI equivalents.
- [x] (Found while running them) The sandbox scripts give each daemon a Trash
      folder inside the sandbox, so the walkthrough never reaches the
      developer's own Trash.

### Acceptance criteria
- Every scenario runs against the sandbox as written.

### Developer observations (Phase 07)
- Run Scenarios 9.5, 9.8 and 10.1 on Windows with `scripts\tui-sandbox.ps1`:
  Move to Trash and `scry rm` land in the sandbox's `alpha\trash`, never the
  Recycle Bin, and `Stop-Process -Name scry -Force` then a relaunch restores
  the draft. Not automated: CI does not run the sandbox scripts, and this
  phase had no Windows host or PowerShell to run the `.ps1` change.

### Evidence

Implemented 2026-12-09 (implement-spec, Phase 06 subagent).

- Files changed: `docs/tui-walkthrough.md` (intro names 016; the launch
  section says each daemon's Trash is a sandbox folder; new Scenario 9, File
  and folder operations, 9.1–9.8, and Scenario 10, Draft recovery,
  10.1–10.2), `scripts/tui-sandbox.sh` and `scripts/tui-sandbox.ps1`
  (`SCRYNED_TEST_TRASH_DIR` = `<sandbox>/<alpha|beta>/trash` for each daemon
  and in the printed `scry tui` command). No Rust code or test changed.
- Scenarios added: 9.1 New folder (nested name, existing folder, a file in
  the way); 9.2 Rename (conflict, Another name, the open document
  following, a name with folders refused); 9.3 Copy to… and Move to… (the
  location browser's levels, conflict and Replace into the sandbox Trash,
  the open document following); 9.4 Duplicate (folder and file, conflict);
  9.5 Move to Trash (confirmation, Deleted on host, Save restores); 9.6
  progress, Hide, File operations in progress and Cancel on a 500-file
  transfer; 9.7 a folder moved between workspaces (conflict, Another name,
  the document following into beta, source deleted permanently); 9.8 CLI:
  `mkdir`, `mv`, `cp` (`-r`), `rm`, `--replace`, `--permanent`,
  `--to-connection`, the trailing-`/` and relative-path refusals, `scry
  edit` list and `--resume`; 10.1 kill mid-edit, second instance read only,
  relaunch restores, Save releases; 10.2 the file changed while down, Save
  conflicts, Review › Keep my draft, Discard releases. New file with new
  folders cross-references 6.4 steps 4–5 (Phase 04) rather than repeating
  it.
- How each was run: the CLI scenario (9.8) as a shell script of its exact
  commands against `scripts/tui-sandbox.sh --reset --no-tui --dir <scratch>`
  (the default directory held the developer's own running sandbox, left
  alone): every output and exit code as written. The TUI scenarios through
  the terminal driver: a throwaway integration test (deleted afterwards)
  ran the real `scripts/tui-sandbox.sh --dir <scratch> --bin
  app/target/debug -- --glyphs unicode` in a session of a temporary host
  daemon and replayed each scenario's steps (clicks, keys, typed text),
  waiting for each Expected text on screen; "another terminal" steps ran as
  shell commands against the sandbox, checking files, the sandbox Trash and
  the recovery records. A crash was a `SIGKILL` to that sandbox's `scry tui`
  (found by its `SCRYNE_CLIENT_DIR`); `pgrep -f 'target/debug/scry tui'`
  was checked to match it, but the walkthrough's `pkill` itself was not run,
  so as not to end the developer's own TUIs. The second instance in 10.1 was
  a second interactive `scry tui` with the printed environment. All of 9.1–9.7
  and 10.1–10.2 passed as written. Text fixed after the runs: the browser
  opens with its ✓ row selected (one ↓ reaches the first folder); a notice
  is cut at the status line's end; the follow checks in 9.3 and 9.7 became
  observable (a line appended to the moved file appears in its tab); 9.6
  uses 500 files so a person can reach Hide and Cancel. Not run here: the
  Windows (`.ps1`, PowerShell commands) variants.
- Checks (run although no Rust changed): `cargo fmt --check` pass; `cargo
  clippy --workspace --all-targets` pass; `cargo test --workspace` pass (694,
  as after Phase 05); both wasm32 builds pass; Windows cross clippy and build
  pass; `cargo audit` pass (the 11 existing allowed warnings, none new);
  `cargo deny check licenses` pass. `bash -n scripts/tui-sandbox.sh` pass.
- Findings:
  1. The sandbox scripts did not set a test Trash, so a walkthrough Move to
     Trash, `scry rm` or Replace reached the developer's real Trash (Phase
     03 set `SCRYNED_TEST_TRASH_DIR` only for test worlds). Fixed in the two
     scripts in this phase (they are the walkthrough's harness, not product
     code); the `.ps1` change is untested (observation above).
  2. New folder with a name in the way reopens the dialog with the reason
     but leaves the status line saying `Making folder ……`, as if still
     running (`entries.rs` `ended`, the `Exists` arm for `Mkdir` sets no
     notice). Minor; not fixed.
  3. A document moved to another workspace or project keeps its tab's
     `home` (`App::follow` moves the view, presentation and placement, not
     `tab.home`), so in Focus mode it stays with the source project and
     hides while the destination is active. The spec does not say which
     project it belongs to; for the developer to decide. 9.7 states the
     current behavior and names this finding.
  4. After a restored draft is saved, further typing shows `Editing draft ·
     restored from the last run` again: `restored` is not cleared by the
     confirmed save. Minor; not fixed, not in the walkthrough.
- Developer observations added to Phase 07: the Windows sandbox run above.

## Phase 07 - Developer testing

Goal: the developer records the few observations no test can make, with the daily-use spec's hand testing.

Deferred by the developer (2026-12-10) until the daily driver (017–022) is
ready; integration tests stay current meanwhile.

### Tasks
- [-] Record the observations listed under Phases 01, 02 and 06 (deferred).
- [ ] Look over each dialog in the review captures (015) or a real terminal.
- [ ] Chosen fixes go to the next daily-use spec not yet planned (017–022).

### Acceptance criteria
- Every observation is marked passed, failed or deferred by the developer.
