# Plan 013-scryned

Spec: [013-scryned-spec.md](013-scryned-spec.md). Decisions:
[questions 06](013-scryned-questions-06.md) and
[questions 07](013-scryned-questions-07.md).

Status: Phases 01–13 and 15 complete; CI is green on all three runners at 1e9cca2 (Phases 09–13 included). The Mac and Windows smoke runs passed at a6478cf. Phase 14's agent part is done; its developer runs are paused by the developer (2026-12-03), with Windows W08, W11–W16, W18 and the `rows.ps1` results ([015](015-groundwork-spec.md) replaced `windows-rows.ps1` with `app/integration-tests/platform/rows.ps1`), Mac mini M10–M13 and a Mac rerun of the post-run fixes, Ubuntu U1–U3, and the optional MacBook Air A1–A5 still pending. 013 stays open until they are recorded. Every phase ends with the `AGENTS.md` verification passing.
Before Phase 01, the developer tags the current commit as the last GPUI and
protocol 0.1 state (`gpui-trial-final` points at an older commit) and installs
MinGW-w64 (`sudo apt install mingw-w64`) for the Windows compile check.

## Gaps

- The GPUI app is the workspace root package (`app/Cargo.toml:1-15`); R4 needs
  a virtual workspace manifest. Removing it clears RUSTSEC-2026-0594 (`cookie`
  via `lb-wry`).
- `crates/scryned/src/pty.rs:7-55` is Unix only: descriptors, `pre_exec`,
  `setsid`, `poll`.
- The detached `scryned start` launcher is in `crates/scryne-transport/src/launch.rs:1-3`,
  a crate Phase 01 removes.
- There is no `.github/` directory; R4.2 needs a new workflow.

## Acceptance map

Rows are from the
[012 matrix](012-scryned-design-final-review.md#behavioral-acceptance-matrix),
scoped to 013. "Developer" observations are run and recorded by the developer;
the agent marks them `[!]` with "awaiting developer evidence", never `[x]`.
Rows not listed (A27, A31–A33, A36, A38–A45) and the browser rows of the
platform table belong to the client spec. On Windows, the manual test (R5.2)
replaces every row; a row it does not cover is an evidence gap.

| Row | Phase | Automated on Linux in 013 | Developer or deferred |
| --- | --- | --- | --- |
| A01 | 06 | Two daemons with equal names stay separate; membership per daemon | Client layout: client spec |
| A02 | 06, 09 | Concurrent metadata (06) and attention acks (09), stale revisions, restart incarnation | — |
| A03 | 12 | Local, SSH to localhost, Podman, `--docker` through `podman-docker`, private WSS: bootstrap, token, list, attach, end, route loss | Mac → Ubuntu SSH (M7), Mac → Podman on the Mac (M9), Windows → Ubuntu SSH (W19): pass. Windows → Mac and private WSS (W20, W21): gaps, further runs pending developer evidence. Docker Engine: gap |
| A04 | 15 | TypeScript client vs `scry`: pass (`scripts/node-clients.py a04`; [015](015-groundwork-spec.md) replaced it with `app/integration-tests/tests/conformance.rs`) | — |
| A05 | 05 | Descriptor owner and mode, stale descriptor, wrong key or workspace | macOS modes (M3) and Windows DACL (W05): pass; Windows DACL also a CI test |
| A06 | 05 | Allowed, disallowed, null and absent Origin; token always required | Real browser page: client spec |
| A07 | 05 | Lost issue, revoke, connection close per token | Client drafts: client spec |
| A08 | 03, 05 | Parser rules (03); dispatch and close rules (05) | — |
| A09 | 07, 10 | Download and input streams (07); upload mismatch (10) | — |
| A10 | 05, 12 | Initialize, ping and close bounds on a test clock (05); helper loss (12) | Sleep and wake on the Mac (M6, M8): pass. MacBook Air laptop sleep (A4, A5, optional): pending developer evidence |
| A11 | 05, 07, 10 | As rewritten in Phase 02: lookup before retry, retained-record dedup, no client replay; for `credential.issue` (05), `terminal.create` (07), `file.save` (10) | — |
| A12 | 05 | Cancel, deadline, ack, full journal | — |
| A13 | each, 13 | Each phase bounds its own allocators; 13 stresses all and panics a worker | — |
| A14 | 06 | Paged snapshot under updates, stale cursor, history overflow | — |
| A15–A18 | 07 | All observations | — |
| A19 | 07 | Recordings in `crates/scryned/tests/recordings`, malformed update, double disconnect | Live vim, less and agent CLIs: smoke (08), M5, M8, L5, W07: pass. Windows cmd.exe and agent CLI (W08, W13): pending developer evidence |
| A20 | 07, 09 | Exit, retention and eviction at scaled-down limits (07); attention (09) | — |
| A21 | 13 | Idle daemon, client and daemon kill, SIGTERM, stop revision, drain race, retire lock | Reboot, sign-out, launchd (M10–M12), systemd (U1–U3), Windows kill and sign-out (W16, W18): pending developer evidence. arm64 (L7): gap |
| A22 | 09 | Shared attention, competing acks, client-free monitoring | Client layout: client spec |
| A23 | 10 | File service | Client cache: client spec |
| A24, A28, A34 | 10 | Daemon conditional save, `unchanged` after byte compare, create-if-absent restore | Merge and close UI: client spec |
| A25, A26, A29, A35 | 10 | All observations | APFS (M3): pass. Case-sensitive APFS (M13) and NTFS (W11, W12): pending developer evidence |
| A30 | 10 | Failures injected through the storage and filesystem adapters | Real full disk: gap |
| A37 | 10 | Scope resolution, percent escapes, symlink confinement on handles | Link navigation: client spec |
| A46 | 11 | Git reads, name and text search, cancel, disconnect, large output | Mutating extensions: outside 013 |

| Environment | Evidence | Phase |
| --- | --- | --- |
| Ubuntu x86-64 (this machine) | Every automated cell; CI `ubuntu-latest`. U1–U3: pending developer evidence | each |
| Linux arm64 | `scryned` in Podman on the M4 Mac mini: L1–L6 pass; L7 gap | 14 |
| macOS (M4 Mac mini; MacBook Air optional) | CI `macos-latest`; M1–M9 pass. M10–M13, a rerun of the post-run fixes and A1–A5: pending developer evidence | 08, 14 |
| Windows (dual-boot x86-64) | CI `windows-latest`; smoke (08); W01, W02, W05, W07, W19 pass, other recorded rows gaps. W08, W11–W16, W18 and `rows.ps1`: pending developer evidence | 08, 14 |
| Podman on Ubuntu and on the Mac | Automated (12); on the Mac M9, L3, L4: pass | 12, 14 |

## Phase 01 - Workspace reset

Goal: the workspace holds only code that moves forward to 0.2.

### Tasks
- [x] Make `app/Cargo.toml` a virtual workspace. Remove the GPUI app (`src/`,
  its binaries, assets, scripts and GPUI-only dependencies and lints).
- [x] Remove the 0.1 wire: envelope, 0.1 messages, `scryne-client` 0.1 state,
  `scryne-transport` links, 0.1 `scry` and their tests.
- [x] Keep reusable parts building: `scryne-status`, the terminal model
  (`crates/scryned/src/term`), PTY and process code, terminal recordings, and
  the detached launcher moved into `scryned`.
- [x] Update `AGENTS.md`: verification commands without `--features trial`,
  and the float-cast rule for the crates that remain.

### Acceptance criteria
- Verification passes with only the kept crates, including `cargo audit`.
- No GPUI or 0.1 wire code remains in the tree.

### Out of scope
- Any 0.2 behavior.

### Risks / blockers
- Stop if the developer's tag does not exist on the commit before removal.

### Evidence
- Tag `gpui-protocol-0.1-final` is on 07e90c6, the commit before removal.
- Workspace: `scryne-status` and `scryned` (terminal model, PTY, launcher in
  `launch.rs` with a caller-supplied liveness probe, log). `cargo audit`: 59
  crates, no advisories.
- Tests: 82 status, 9 scryned unit (2 new launcher tests), 3 fidelity.
- Lints `cast_precision_loss`, `unsafe_derive_deserialize`, `unused_self`,
  `used_underscore_binding` and `many_single_char_names` went with GPUI.
- `prototypes/gpui-trial` is outside the workspace and stays, as an
  earlier trial kept under the docs layout rule.

## Phase 02 - Contract corrections

Goal: the protocol reference is consistent before any type or fixture is
generated from it.

### Tasks
- [x] Input: credit is flow control only and returns when a frame is
  consumed, written or refused; add `event.inputDelivered {attachmentId,
  offset, length}`, coalesced within `inputCreditCoalesceMs`; fix the wire
  example.
- [x] Saves: replace follows a final link to a target inside a registered
  root and refuses otherwise; create never follows a link; writers serialize
  on the resolved native target.
- [x] Light save: the pending-save record and refused-storage behavior of
  spec R2.1 replace "needs no recovery store".
- [x] Ranged reads: one whole-file hash per read; later ranges check length,
  modified time, change time and `nativeId`; the client verifies the digest.
- [x] Private WSS: certificate and key files named in daemon settings.
- [x] Session row `projectId: Id|null`; one name, `operation.ack`, everywhere.
- [x] Make `WatchRule` self-contained: enums, bounds, regex dialect, matching
  and reset. Define focus aggregation across clients and its cleanup.
- [x] Bound request-ID history per connection and total control-message work
  (credit, finish, focus, ping).
- [x] Rewrite A11 in the 012 matrix around client no-replay and retained-record
  deduplication; scope A46 to core Git and search.

### Acceptance criteria
- `docs/scryned-protocol.md` and `docs/daemon-architecture.md` agree with each
  other and with the spec.
- Each corrected rule has a wire example or a named Phase 03 fixture.

### Out of scope
- Code.

### Risks / blockers
- A correction that would change an accepted product decision stops the run.

### Evidence
- `docs/scryned-protocol.md`: input outcome events and table, link and lock
  rules for saves, one-hash ranged reads, light pending-save record, settings
  file table with listener `certificateFile`/`keyFile`, nullable session
  `projectId`, self-contained `WatchRule`, focus aggregation,
  `requestIdHistory` and `controlPerSecond` limits, and a "Conformance
  fixtures" table naming the fixture for each rule without a wire example.
- Wire examples added or fixed: delivered input with returned credit, refused
  input with returned credit, B's delivery at offset 1, save through a link
  outside every root. `operation.ack` was already the only name.
- `docs/daemon-architecture.md` and the design page's input text and
  playground follow the same rules. A11 and A46 rewritten in the 012 matrix.

## Phase 03 - Protocol crate

Goal: an I/O-free `scryne-protocol` holds every 0.2 type and codec.

### Tasks
- [x] JSON-RPC 2.0 envelopes, batches, error codes and data, with depth and
  size bounds.
- [x] Shared types: `Id`, `U64` as decimal strings, `Revision`, `Digest`,
  `Location`, `FileRef`, rows, mutation fields and page fields.
- [x] The 16-byte binary frame codec and stream descriptors.
- [x] The limit table as one typed structure with defaults.
- [x] Golden tests from every wire example in `docs/scryned-protocol.md`,
  including the 3037-byte checkpoint fixture and its SHA-256, plus the
  fixtures Phase 02 names.
- [x] Build check for `wasm32-unknown-unknown`.

### Acceptance criteria
- Every documented example decodes and re-encodes to equal JSON.
- A08's parser cases fail with the documented error.

### Out of scope
- Sockets, method behavior.

### Risks / blockers
- Duplicate-key rejection may need a custom deserializer; `serde_json` accepts
  duplicates by default.

### Evidence
- `crates/scryne-protocol`: strict JSON (`json.rs`), envelopes and request-ID
  history (`rpc.rs`), types, rows, 68 methods with classes and checks,
  11 events, `screen-v1`, frames, 65 limit keys. No I/O; `sha2` only.
- `tests/golden.rs` reads every `json` block of the protocol reference: all
  requests, results, errors and events round-trip; the checkpoint is 3037
  bytes, digest `833330f2…`, and re-encodes byte for byte. All 20 named
  fixtures in `fixtures/` round-trip.
- A08 parser cases: malformed JSON, duplicate keys, depth, empty and
  oversized batches, duplicate batch IDs, notifications, unknown method,
  field and enum. Unsupported version and capability are daemon rules
  (Phase 05).
- The wasm32 build is now an `AGENTS.md` verification step. The protocol
  reference now states three choices the code made: duplicate keys and
  depth are `-32700`, an oversized batch is one `-32600`, and
  `operation.recovery` returns `{stream}` and takes `credit`.
- Tests: 35 unit, 3 golden.

## Phase 04 - Platform adapters and CI

Goal: platform-specific behavior sits behind interfaces, and every push is
checked on all three operating systems.

### Tasks
- [x] Interfaces for PTY and process groups, protected storage, filesystem
  (handles, atomic publish, no-replace create, link resolution) and launcher.
- [x] Move the Unix PTY, process and launcher code behind them with its tests.
- [x] Windows implementations: ConPTY on blocking threads, job objects that do
  not tie the daemon to its launcher, DACL-protected storage, detached launch.
- [x] Windows compile check on Linux (`x86_64-pc-windows-gnu`, MinGW-w64),
  added to `AGENTS.md` verification.
- [x] `.github/workflows/` workflow: the `AGENTS.md` verification on
  `ubuntu-latest`, `macos-latest` and `windows-latest` for every push, uploading
  `scryned` and `scry` for each as artifacts.

### Acceptance criteria
- Linux tests pass through the interfaces; Windows code compiles.
- Tests that need a Unix PTY or a ConPTY are gated by platform, not skipped.

### Out of scope
- Running on a Mac or Windows machine (Phases 08 and 14).

### Risks / blockers
- CI results exist only after the developer pushes; the first run is recorded
  at Phase 08.

### Evidence
- `scryned::platform`: `Terminals`/`Terminal`/`Process`/`Ender` traits,
  protected storage, `stamp`, `resolve`, `publish_replace`,
  `publish_create`, `case_sensitive`, detached launch. `platform/unix` and
  `platform/windows` implement them; `launch.rs` and `log.rs` use only them.
- Windows: ConPTY with blocking pipes, each session in its own job
  (kill-on-close; started suspended, then assigned); daemon launched
  `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`, breaking away from the
  launcher's job when allowed; storage owned by the user with a protected
  DACL for the user's SID, checked on handles, reparse points refused.
- Gated tests: 4 Unix PTY, 3 Unix storage, 1 Unix publish; 2 ConPTY, 1
  Windows storage, 1 Windows publish (`cfg(windows)`, run in CI).
- The Windows clippy and build checks are in `AGENTS.md` and pass on Linux
  with MinGW-w64. `.github/workflows/ci.yml` runs the verification on three
  OSes and uploads `scryned` (and `scry` from Phase 05). Not yet run: the
  developer pushes, and the first run is recorded at Phase 08.
- Tests: 35+3 protocol, 82 status, 15 scryned unit, 3 fidelity.

## Phase 05 - Connection, credentials and operations

Goal: `scry` logs in over WSS, and every mutation has a durable outcome.

### Tasks
- [x] Daemon listener on `tokio`, `tokio-tungstenite` and `rustls` with the
  `ring` provider; `rcgen` ECDSA certificate, protected endpoint descriptor,
  `scryne.rpc` subprotocol, Origin allowlist, extra listen addresses from
  settings, heartbeat. Record each crate and its reason in `app/Cargo.toml`.
- [x] `connection.initialize` with version negotiation and limits.
- [x] Operation journal: admission before side effects, deduplication,
  24-hour retention, `operation.get/cancel/ack`, unknown outcomes.
- [x] Credential store with verifiers, `scryned token new/list/revoke`,
  `credential.issue/list/revoke` as journaled mutations; revocation closes
  connections.
- [x] Client core: connection state machine, backoff, heartbeat, several
  daemons keyed by workspace, pending-operation records through a storage
  trait with lookup before retry. No I/O; `wasm32` build stays green.
- [x] Native host adapter: sockets, clock, OS credential store, descriptor pin.
- [x] `scry` starts a missing local daemon through the launcher.
- [x] `scry login`, `use`, `version`, `token issue/list/revoke`,
  `op get/cancel/ack`; exit status for success, failure with no effect and
  unknown outcome.
- [x] Enforce and advertise the connection, request and operation limits.

### Acceptance criteria
- Phase 05 cells of the acceptance map pass.

### Out of scope
- Routes other than local (Phase 12).

### Risks / blockers
- Largest phase; stop and report if it outgrows this list rather than split it
  silently.

### Evidence
- Daemon: `server/` (upgrade checks, connection loop, dispatch, token
  buckets), `daemon.rs` (writer lock, `workspace.json`, TLS identity under
  `state/tls`, credential store, journal, listeners, descriptor removed at
  SIGTERM/SIGINT), `credentials.rs`, `journal.rs`, `ops.rs`; `scryned serve
  [--detached] | start | token new/list/revoke | version`.
- Client core `scryne-client`: `Connection` state machine, `Backoff`
  (jittered 1–30 s, reset after 30 s healthy), `Pool` keyed by workspace,
  `PendingStore` with `reconcile` (lookup before resend; past retention is
  unknown). Its wasm32 build is in `AGENTS.md` and CI.
- `scry`: TLS 1.3 verifier accepting only the descriptor's SPKI pin; profiles
  and pending records under the client's `scryne` directories; Keychain or
  Credential Manager, protected file on Linux; starts `scryned` through the
  launcher; exit 0/1/2/3. `scry` is in `scripts/static-build.sh`.
- Acceptance: A05 (`untrusted_descriptors_fail_before_any_secret_is_sent`:
  wrong key, wrong workspace, mode 0644; macOS modes at 14, Windows DACL in
  CI), A06 (`origins_paths_and_subprotocols`), A07
  (`tokens_issue_once_revoke_one_and_close_only_its_connections`,
  `a_revocation_at_the_command_line_closes_connections_within_seconds`), A08
  (`dispatch_and_close_rules`, `unauthenticated_connections_may_only_initialize`,
  `oversized_text_and_bad_frames_close`), A10
  (`initialize_and_heartbeat_bounds` on a paused clock; client bounds in
  `scryne-client`), A11 (issue dedup and mismatch;
  `a_lost_reply_is_an_unknown_outcome_looked_up_and_never_replayed`), A12
  (`ops` tests, `a_full_journal_refuses_before_any_effect`); limits:
  `connection_and_authentication_limits`, `request_and_control_rates`.
- Protocol doc: an authenticated initialize for another workspace is
  `notFound` with the daemon's `workspaceId`, then close 1008.
- Tests: 36+3 protocol, 82 status, 29 scryned unit, 11 connection, 2 daemon,
  3 fidelity, 8 client core, 6 scry unit, 4 scry CLI. All seven `AGENTS.md`
  checks pass; `cargo audit` reports no advisories.

## Phase 06 - Shared state and workspace metadata

Goal: clients see one synchronized state of roots, projects and profiles.

### Tasks
- [x] `state.subscribe/page/ready`, `event.state`, `event.resyncRequired`,
  snapshot and event-history limits.
- [x] Roots, projects and session membership with revisions, including
  orphaned sessions.
- [x] `profile.list` and `daemon.settings` from the settings file, with the
  captured login environment.
- [x] Client core sync.
- [x] `scry daemon inspect`, `project` and `root` commands.

### Acceptance criteria
- Phase 06 cells of the acceptance map pass.

### Out of scope
- Session and attention services (Phases 07, 09).

### Risks / blockers
- Sync tests may use synthetic session rows; they do not count as Phase 07
  evidence.

### Evidence
- Daemon: `state.rs` (rows, workspace event journal bounded by
  `eventHistoryBytes/Ms`, immutable snapshots with 60 s cursors and byte
  limits, subscriptions staged then released after the `state.ready` reply,
  resync on a gap or a full connection queue), `workspace.rs` (roots,
  projects and session membership with revisions, persisted in
  `state/shared.json` before publication; profiles from settings),
  `environment.rs` (login-shell capture once per start, `env` applied,
  `scrubEnv` removed), `names.rs`; `daemon.settings/environment/inspect`,
  `profile.list`. Shared mutations require synchronized core kinds.
- Client core `sync::View`: staged snapshot published whole, events in
  order, gap or resync keeps a stale view, resume cursor per incarnation.
- `scry daemon inspect`, `root list/add/remove`, `project
  list/add/set/remove`; mutations take `--rev`; IDs may begin with `-`.
- Acceptance: A01 (`two_daemons_with_equal_names_stay_separate`), A02
  (`concurrent_clients_conflict_on_stale_revisions_and_state_survives_restart`;
  attention acks at 09), A14 (`state` unit tests: paging under updates,
  stale and foreign cursors, expiry, history overflow, slow connection;
  `shared_mutations_need_sync_and_publish_events_in_order`). Session
  membership: `projects_refuse_or_orphan_their_sessions_and_sessions_move`
  on synthetic rows, as the Phase 06 risk allows.
- Fixed on the way: `flock` is shared with a child between fork and exec,
  so the writer lock retries for one second before refusing; `scry` waits
  on HTTP 429 using `Retry-After` within its 10 s connect bound;
  `serde_json` keeps object order (profile order); `RpcError` data is boxed.
- Protocol doc: default `profiles`, and `Retry-After` on 429.
- Deferred to the phase that owns them: settings reload and
  `event.settingsChanged` (not in this phase's tasks), repository discovery
  on `root.add` (11), `project.remove` ending sessions (07, done there),
  `WatchRule` regex checks (09).
- Tests: 36+3 protocol, 82 status, 38 scryned unit, 11 connection, 2 daemon,
  5 shared state, 3 fidelity, 11 client core, 6+5 scry. All seven
  `AGENTS.md` checks pass.

## Phase 07 - Terminals

Goal: sessions run, attach and hand off control through 0.2.

### Tasks
- [x] `terminal.create` by launch profile or argv; resume, rename, clear, end,
  remove and exit retention.
- [x] `screen-v1` checkpoints and updates from the terminal model; scrollback
  paging; colour and size query replies.
- [x] Input streams with `event.inputDelivered` and `event.inputRefused`,
  five-second leases, generations, `held` refusal, `terminal.takeControl`,
  resize by the holder.
- [x] Stream scheduler with credit and slow-client shedding.
- [x] Client core: terminal reconstruction and input control; uncertain input
  reported, never resent.
- [x] `scry ls`, `new`, `attach` (with `Ctrl+]`), `resume`, `rename`, `end`,
  `remove`.
- [x] Enforce terminal, stream and input limits.

### Acceptance criteria
- One connection holds 40 live attachments (`streamsPerConnection` default
  128, raised from 24 by owner decision on 2026-11-25: twelve projects with two
  reviewer agents and a Git terminal each), all attached after a reconnect.
- Phase 07 cells of the acceptance map pass, including refusal → takeover →
  new input, more than a window of refused bytes, short PTY writes, and loss
  between delivery and report.

### Out of scope
- Attention from terminal output (Phase 09).

### Evidence
- Daemon: `term/screen.rs` (screen-v1 model, history counted per scroll and
  trimmed at the cap), `terminals/` (one task per session owning emulator,
  PTY threads, attachments and the control lease; launch planning; calls),
  `server/streams.rs` (per-connection table, credit, round-robin, 30 s
  stall, overflow resets a slow viewer). Exited screens persist as
  `state/terminals/<id>.screen` and are evicted oldest first by
  `exitHistoryBytes/Ms`; restart marks running sessions `lost`.
  `project.remove` with `end` ends the confirmed sessions.
- Client core: `terminal::Replica` (verified checkpoint, atomic in-order
  updates), `input::Input` (held bound, credit, delivered/refused,
  uncertain on loss). `scry` terminal commands; `attach` uses raw mode
  (termios, Windows console VT) and redraws the active screen.
- Acceptance (`tests/terminals.rs`, `tests/screen.rs`, `scry/tests/cli.rs`):
  40 attachments on one connection and after reconnect; refusal → takeover →
  input; more than a window of refused bytes; short PTY write; one winner
  for simultaneous input; lease lapse; holder disconnect frees control;
  slow viewer reset; double interrupted checkpoint; A11 create dedup; A20
  exit, eviction, restart; recordings; out-of-order or over-credit input
  closes 1002; session, stream and state limits; real-shell OSC 11 and
  CSI 18t replies. Loss between delivery and report: client-core unit test.
- Fixed on the way: terminal events now count against the event queue;
  credit for an already-ended stream is harmless; same-millisecond exits
  evict in exit order; a wrong-stream frame closes 1002 as specified.
- Limitations: `terminalStateBytes` bounds history by measured cell size
  (about 5,800 rows at 120 columns by default); CSI 16t is not answered;
  `liveCwd` stays null; `scry attach` shows the active screen without
  local scrollback.
- Tests: 36+3 protocol, 82 status, 49 scryned unit, 11 connection, 2 daemon,
  5 shared state, 3 fidelity, 3 screen, 19 terminals, 18 client core, 9+6
  scry. All eight `AGENTS.md` checks pass.

## Phase 08 - Native smoke gate

Goal: the slice so far runs on a Mac and on Windows before more services are
built on it.

### Tasks
- [x] Write `docs/platform-testing.md`: install prerequisites per OS (CI
  binaries or a source build), and a smoke script: start the daemon, connect,
  launch, type, resize, exit the client, reattach, end.
- [x] Developer: push, record the first CI run, fix failures.
- [x] Developer: run the smoke script on the M4 Mac mini and on Windows and
  record host, build and result here. Both are recorded below, passing on
  their reruns, the Mac again at a6478cf with the Windows fixes.

### Acceptance criteria
- CI is green on all three runners; both smoke runs recorded as passing, or
  failures fixed and rerun.

### Out of scope
- The full Windows manual test (Phase 14).

### Risks / blockers
- `implement-spec` stops here until the developer records results. WSL does
  not count as Windows.

### Evidence
- `docs/platform-testing.md` written and linked from `README.md`. Its
  non-interactive steps (start, token, login, root add, new, ls, end,
  inspect) were dry-run on Linux with isolated directories; interactive
  attach and resize are the developer's to check on each OS.
- CI run 45832478087 (commit d29519a): Ubuntu green. macOS failed clippy:
  `TIOCSWINSZ` is `c_ulong` there, not `c_uint`. Windows failed `cargo test`
  in `scry`: the `dirs` test used `/c`, which is not absolute on Windows.
  Checkout and upload-artifact ran on deprecated Node 20. Fixed: `request`
  takes either width, the test uses a per-OS absolute path, the actions are
  v7, and the unused `scryne-status` dependency of `scryned` is removed. The
  macOS fix was checked with a local `aarch64-apple-darwin` clippy, which
  reproduces the failure without it. Windows tests after `scry` have not
  run yet.
- CI run 45840407386 (fff1ec1): Ubuntu green. Both failures were in `scry`
  CLI tests. macOS: the long temp path wrapped past 80 columns, so the screen
  match now ignores escapes and line breaks (reproduced on Linux with a long
  `TMPDIR`). Windows: the root test expected the `\\?\` form that the daemon
  correctly strips for display.
- CI run 45841777820 (1793011): Ubuntu green. macOS: BSD `od` wrapped the
  OSC 11 reply across rows, so `shows` now matches across wraps. Windows:
  `scryne-status` cwd tests use Unix paths, which are not absolute there.
  They are now Unix-only, and OSC 7 file URLs naming a drive (`/C:/...`)
  now give `C:/...` on Windows. CI tests run `--no-fail-fast`.
- CI run 45842713337 (c8029fa): Ubuntu and macOS green. Windows ran every
  test for the first time; 21 failed. Terminal tests pre-created state that
  an elevated runner gives to Administrators, so they now create it as the
  daemon does. Settings `env` and `scrubEnv` now match names ignoring case
  on Windows (`Path` is `PATH`). One test expected the `\\?\` display form.
  Of the two ConPTY tests, one expected quoting the C runtime does not need,
  and the other found no output.
- CI run 45844583626 (cacac0e): Ubuntu and macOS green; Windows down to 2.
  The missing ConPTY output had gone to the test runner's stdout: a program
  inherited `scryned`'s redirected standard handles in place of the
  console's. It now starts with `STARTF_USESTDHANDLES` and invalid handles.
  This would have blanked every Windows session of a detached daemon. One
  more test expected the `\\?\` display form.
- CI run 45845841820 (a48276c): green on Ubuntu, macOS and Windows, with
  `scryne-macos-latest` and `scryne-windows-latest` artifacts for the smoke
  runs.
- `scripts/smoke.sh` and `scripts/smoke.ps1` run the smoke test and write a
  log with a PASS or FAIL per check; `docs/platform-testing.md` now points to
  them. `smoke.sh` passed all 18 checks on Linux. `smoke.ps1` is unrun.
- Mac smoke run, first attempt (`scryne-smoke-20261126-092105.log`): macOS
  27.0.1 (26A434), arm64, Mac16,10, `/bin/zsh`, the CI `scryne-macos-latest`
  artifact (`scryned a259ebc3d79fd1a4`, `scry 20cb63a9ddadb1d1`). FAILED, 2
  of 21 checks: the manual full-screen and resize ones. One cause, in `scry
  attach`: it never told the session the size of the terminal it attached to.
  It sent `terminal.resize` only when the local window changed while
  attached, and only while holding control, which is free again five seconds
  after the last keystroke. `smoke.sh` creates the session with stdout
  through a pipe, so `local_size` fell back to 80x24 and the session stayed
  there: vim drew into an 80x24 corner of the window (reproduced on a 120x40
  PTY: the banner frame was 24 rows of 80 columns), and a window resized
  after any typing pause was dropped, so `tput cols` kept the old width.
- Fixed in `crates/scry/src/terminal.rs`: `plan` reads the session row
  against the local window, and the holder resizes, a free terminal is taken
  with the size, since `terminal.takeControl` carrying one is the only way to
  resize a terminal nobody holds, and a terminal another client holds is left
  alone and clipped, as before. An explicit `attach --take` sends no size and
  lets the holder's resize follow the checkpoint. Each window size is
  asked for once per attach, kept across the reattachment a resize causes, so
  clients of different sizes settle instead of trading the size every five
  seconds. Measured on one session born 80x24 with three attached clients: A
  alone at 120x40 gets 120x40; B attaching at 90x30 gets 90x30 and A clips to
  it; A typing does not win the size back; A resizing to 100x35 gets 100x35
  and B clips; C attaching at 70x24 while A holds control stays clipped and
  does not retry, so it adopts its window only by resizing it or by
  `attach --take`.
- Also fixed there: a resize drops the resized attachment's streams, so a
  `stream.finish` or `terminal.ready` that lost that race was refused
  `NotFound` and `scry attach` exited 1 with "No download stream 1" instead
  of attaching again. An attachment call refused `NotFound` is now a reset,
  which the attach loop already answers by attaching again. This was
  reachable whenever another client resized while this one was taking its
  checkpoint; reproduced by making the takeover carry a size, which resizes
  at exactly that moment, and the client now stays attached with no error.
- Tests: unit
  `the_window_size_resizes_as_holder_and_takes_a_free_terminal` and
  `a_dropped_attachment_reattaches_and_other_refusals_fail`, and CLI
  `attaching_on_a_terminal_resizes_the_session_to_the_window`, which attaches
  on a PTY of its own at 100x30 and waits for the session's `stty size` to
  report it; it fails against the unfixed client. 10 scry unit, 6 scry CLI.
- Mac smoke runs after the fix, on the same host against a local `cargo build
  --release`: `scryne-smoke-20261126-101803.log` (`scryned 294577ad736bd9f6`,
  `scry 209cf4bc19de7dfe`) with the window-size fix, and
  `scryne-smoke-20261126-114637.log` (`scry 4f2109d2e39eb03b`) with every fix
  here. Both RESULT PASSED (21 checks), the three manual ones (colour, full
  screen, resize) among them.
- Verified on the Mac: `cargo fmt --all -- --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo test --workspace` (20
  suites, no failures) and both WASM builds pass. The two Windows checks and
  `cargo audit` need MinGW-w64 and `cargo-audit`, which this Mac does not
  have, and CI covers the first two; no dependency changed.
- Windows smoke run, first attempt (`scryne-smoke-20261126-123751.log`):
  Windows 11 Pro 10.0.26200, AMD64, Windows PowerShell 5.1.26100.9444, a
  local MSVC `cargo build --release` of b12a4cd (`scryned.exe
  3776c70ab1675d1a`, `scry.exe 71beb895ca3ee0e1`). It hung at `scryned.exe
  start`, and once that daemon was stopped, at `scry login`. Four problems
  followed, each reproduced before its fix.
- The hang: `Command` on Windows hands a child every inheritable handle, so
  the detached daemon inherited the starter's stdout and stderr, and a reader
  of those pipes waited for the daemon to exit. `scryned start` exited in
  54 ms; its stdout stayed open until the daemon was killed. `scry` starting
  a missing daemon did the same. Fixed in `platform/windows/launch.rs`:
  `spawn_detached` first makes the process's standard handles
  non-inheritable. Test `scryned/tests/launch.rs` (Windows only) runs
  `scryned start` with its output piped and expects it to close within 5 s;
  it times out without the fix.
- Login: Windows PowerShell on a UTF-8 console starts text it pipes to a
  program with a UTF-8 byte-order mark, so `scry login` read
  `\u{FEFF}<secret>` and was refused `Authentication failed`. .NET Framework
  writes the same mark first into a redirected stdin, so the first line
  `smoke.ps1` typed through `scry attach` reached the shell as
  `\u{FEFF}echo`. `read_secret` and piped `scry attach` input now drop a
  leading mark, holding a partial one until it can tell. Tests: CLI
  `login_tokens_and_operations` now logs in with a mark and CRLF, and fails
  without the fix; unit `a_byte_order_mark_starting_piped_input_is_dropped`.
- Working directory: roots are canonicalized to `\\?\C:\...`, and sessions
  started there. cmd.exe refuses that form ("UNC paths are not supported")
  and starts in `C:\Windows`. PowerShell shows it as
  `Microsoft.PowerShell.Core\FileSystem::\\?\...`, an 88-column prompt that
  wrapped in the 80x24 session `smoke.ps1` creates; once attach resized the
  session, PSReadLine drew the first paste over the prompt. Fixed in
  `platform/windows/pty.rs`: a program starts in the plain form when Win32
  names the same directory with it (a drive path under 248 characters, no
  device names, no names ending in a dot or space), and in the verbatim
  form otherwise. Tests: unit
  `a_verbatim_drive_path_is_started_in_as_its_plain_path`, and
  `a_program_starts_in_the_plain_form_of_a_canonical_directory`, which runs
  `cmd /c echo %CD%` in a canonicalized directory and fails without the fix.
- The smoke scripts: cleanup ran only if step 8 was reached, and stopped
  every daemon running from the binary's path. Hung runs left daemons,
  scratch directories and credential entries behind, and one run's cleanup
  could stop another's daemon or delete its `smoke` credential. Both scripts
  now clean up in `finally` or an `EXIT` trap, Ctrl+C included, ending
  `RESULT  INTERRUPTED` when stopped early; stop only the daemons they
  started; and log in under a per-run `smoke-<id>` profile. `ls no longer
  lists it` now fails when `ls` fails. The Windows colour check uses
  `Write-Host` colours, since Windows PowerShell never colours
  `Get-ChildItem`; captured screens show console colours, error red and
  PSReadLine highlighting reach `scry attach`. `smoke.ps1` was tested with a
  full and a stopped run beside a daemon already running from the same
  binary; `smoke.sh` only with stub binaries under Git Bash, not on macOS or
  Linux.
- Windows smoke run after the fixes (`scryne-smoke-20261126-143927.log`):
  the same host, a local `cargo build --release` with every fix here
  (`scryned.exe 1d2ddfd22e834c23`, `scry.exe 3fa76ab62b694bed`). RESULT
  PASSED (21 checks), the three manual ones (colour, full screen, resize)
  among them.
- Verified on Windows: `cargo fmt --all -- --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo test --workspace`, both
  WASM builds and `cargo audit` pass. The two `x86_64-pc-windows-gnu` checks
  need MinGW-w64 and lint the Windows code that native clippy already
  covers; CI's Linux job runs them. The Mac runs above predate these changes:
  the `scry` changes touch only piped input and Windows, and the new
  `smoke.sh` cleanup is unrun on macOS.
- CI run 45900172457 (778029a): Ubuntu and macOS green. Windows failed the
  new `launch` test, the first to run a detached daemon there: `scryned
  start` exited 1. `private_dir` made missing parents with `create_dir_all`
  and protected only the last directory, and the runner is elevated, so
  `scryned start` making `state\run` left `state` owned by Administrators and
  the daemon refused it ("another user owns it"). It would refuse the same
  from any elevated terminal. Every directory `private_dir` makes is now this
  user's and private; unit test
  `every_directory_private_dir_makes_is_this_users` fails without the fix
  even unelevated, on the inherited DACL. The `launch` test now reports
  `scryned`'s stderr and the daemon log when start fails.
- CI run 45901427955 (ae8693b): green on Ubuntu, macOS and Windows, the
  Windows fixes from the smoke run included.
- Mac smoke run at a6478cf, every fix here included
  (`scryne-smoke-20261126-165626.log`): the same Mac host, a local `cargo
  build --release` (`scryned a1d096eaa6d3ca88`, `scry 6b9221963f163386`).
  RESULT PASSED (21 checks), the three manual ones (colour, full screen,
  resize) among them.
- The new `smoke.sh` cleanup on macOS, same build: an automated run passed 18
  checks and left no daemon, scratch directory or `smoke-*` Keychain entry; a
  run interrupted with SIGINT after `new` exited 130 with `RESULT
  INTERRUPTED (5 passed, 0 failed)`, stopped its daemon, and removed its
  scratch directory and Keychain entry; a run beside a daemon already serving
  from the same binary passed 18 checks and left that daemon running.
- Verified on the Mac at a6478cf: `cargo fmt --all -- --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo test --workspace` and both
  WASM builds pass. The Windows-target checks and `cargo audit` ran on Windows
  and in CI.

## Phase 09 - Attention

Goal: attention lives in the daemon and every client sees it.

### Tasks
- [x] Attention rows from `scryne-status`, plus OSC 9, OSC 777 `notify`, OSC 99
  and OSC 9;4; `WatchRule` patterns; actions bound to revisions;
  `session.report`; `terminal.focus` with the Phase 02 aggregation.
- [x] `scry inbox`, `read`, `dismiss`, `clear`, `report`.

### Acceptance criteria
- Phase 09 cells of the acceptance map pass; each notification sequence has a
  parser test.

### Out of scope
- Push notifications to suspended clients.

### Risks / blockers
- Focus suppression needs a two-client test.

### Evidence
- Status: `scryne-status` reads OSC 9, OSC 777 `notify`, OSC 99 (chunks by
  `i`, `e=1` base64) and OSC 9;4 (states 1–4; 0 removes the bar and sets
  nothing; other ConEmu OSC 9 numbers are ignored). A notification is a
  `needsInput` report with its text and marks the row unread as a bell does;
  progress is a `working` report. `LineWatcher::with_limit` bounds compiled
  patterns.
- Daemon: `attention.rs` (model per session, rule compile and bounds,
  row-level actions), session task (output, idle prompts, typing counted when
  queued, bell, exit, focus per attachment cleared on detach, reset and
  disconnect, focus in/out to the holder's program, one-second read timer),
  `workspace.rs` (attention persisted in `shared.json`, created with the
  session, removed with `terminal.remove`), `Hub::attention_since` for
  `dismissAll`. Uncompilable rules refuse `terminal.create` with `-32602`
  and settings at load. Attention methods need sync and continue while the
  daemon drains.
- Client core: `View::sequence`. `scry inbox [--all]` prints `sequence` then
  rows; `read`, `dismiss`, `clear` take `--rev`, or `--all --seq`; `report`
  defaults to `SCRYNE_SESSION_ID`.
- Acceptance (`tests/attention.rs`, `scry/tests/cli.rs`): A22 client-free
  monitoring, competing acks and stale click; A02 two clients, stale
  revisions, restart incarnation keeping acknowledgments; A20 exit and error
  attention across reconnect and restart, removal; `watch-rule` and
  `focus-two-clients` fixtures (two clients, detach, disconnect); dismissAll
  sequence and project; report bounds.
- Entering a needs-* status marks unread, as `focus-two-clients` shows and
  spec 006 R4.1 now states (developer decision after Phase 09).
- Open: attention of a session lost at restart keeps its last status; 7501
  `title` does not set the session row's title.
- Tests: 38+3 protocol, 91 status, 18 client core, 54 scryned unit, 8
  attention, 11 connection, 2 daemon, 3 fidelity, 3 screen, 5 shared state, 19
  terminals, 12+8 scry. All eight `AGENTS.md` checks pass.

## Phase 10 - Files and read scopes

Goal: files are read, watched and saved with conditional revisions.

### Tasks
- [x] `file.locate/stat/list`, ranged conditional reads, watches.
- [x] Uploads and `file.save` in replace and create mode with link and alias
  handling, retained recovery and admission limits.
- [x] `scope.open/resolve/close` and scoped reads.
- [x] Client core: the `light` whole-file save with its pending-save record
  and side-by-side conflict.
- [x] `scry stat`, `ls-files`, `cat`, `get`, `put --rev`, `put --create`,
  `watch` and `edit` (`$VISUAL`/`$EDITOR`, keeps the copy on conflict).

### Acceptance criteria
- Phase 10 cells of the acceptance map pass, including two roots addressing
  one file, case aliases and retargeting a link during save.
- Bytes hashed for a ranged read at the size limit are measured and recorded.

### Out of scope
- `file.mkdir/rename/delete` and `file.snapshot-v1`.

### Evidence
- Daemon: `files/` behind the `Disk` adapter (`platform/mod.rs`; tests
  override single boundaries). `observe.rs` makes at most two attempts and
  hashes exact bytes. Revisions are minted per incarnation, keyed on the
  target's parent identity and its name folded by the volume's case rule, and
  bounded at 4096. A minted revision's ranges check length, times, `nativeId`
  and entry without rehashing. `save.rs` runs check, stage, recheck,
  publish and verify under the writer lock. `recovery.rs` keeps the preimage
  and submitted bytes until ack or record expiry, reserved before admission.
  `uploads.rs` verifies the declaration and expires uploads at 30 s and 60 s.
  `watch.rs` polls every 250 ms. `scopes.rs` checks reads on the opened
  handle (`handle_path`). Save dedup excludes `uploadId`
  (`Operations::retained`).
- Client core: `files.rs` has `LightSave` (its pending record holds the
  submitted bytes; a storage refusal gives `NOT_DURABLE`), `side_by_side`,
  `Choice` and `Download`, which checks the whole digest.
- `scry`: `locate`, `stat`, `ls-files`, `cat`, `get`, `put --rev|--create`,
  `watch` and `edit`. A pending save found on connect is reported, and its
  bytes are kept under `saves/`.
- Acceptance (`scryned/tests/files.rs`, `scry/tests/cli.rs`):
  - A23: BOM, CRLF, equal bytes in another file, raw names.
  - A25: `read-ranges-one-hash`, unstable, watch hints, overflow.
  - A24, A28, A34 and A35: two roots, case alias, both links,
    `create-over-dangling-link`, `save-link-retargeted`, restore racing a
    recreation.
  - A26 and A30: injected failures at stage and publish, cancellation, and
    the recovery limit.
  - A29: outcomes and recovery across a restart.
  - A09: upload mismatch.
  - A11: dedup on a new connection, mismatch.
  - A37: escapes, dot segments, links on the handle, retargeting, project
    scope, bounds.
  - Light-save fixtures: client core.
- Measured: a 1 GiB file (`fileObservationBytes`), read as 256 ranges of
  4 MiB on one revision, hashed 1,073,741,824 bytes, once, in about 0.5 s.
  The `sha2` dev profile is at `opt-level = 3`.
- Open:
  - Save fixtures reply `accepted` and send `event.operation`. The daemon
    replies with the final operation, as earlier phases do.
  - Locations of one file share its revision.
  - Root-absolute references resolve from the source's root.
  - Link tests are Unix-only.
  - On Windows, preservation keeps only the readonly attribute.
  - `operation.recovery` buffers a whole part.
  - Case folding is simulated on Linux. Real APFS and NTFS are tested in
    Phase 14.
- Tests: 38+3 protocol, 91 status, 23 client core, 58 scryned unit, 8
  attention, 11 connection, 2 daemon, 3 fidelity, 19 files, 3 screen, 5
  shared state, 19 terminals, 12+9 scry. All eight `AGENTS.md` checks pass.

## Phase 11 - Git and search

Goal: repository reads and search run as daemon services.

### Tasks
- [x] Repository discovery and rows; `git.status/diff/log/worktrees`.
- [x] Name search and text search jobs with output streams and cancellation.
- [x] `scry git` and `scry search` commands.

### Acceptance criteria
- Phase 11 cells of the acceptance map pass.

### Out of scope
- `git.write-v1` and other extensions.

### Evidence
- Git access: the daemon runs the `git` the protocol names
  (`git/command.rs`, `tokio` `process`). Commands are read-only with
  `--no-optional-locks`, fsmonitor off and no pager, prompt or colour. Repo
  variables are scrubbed. Runs are capped at `gitConcurrency` and killed at
  their deadline. A missing `git` is `unsupported`. Windows uses
  `CREATE_NO_WINDOW`.
- New dependencies: `ignore` 0.4 and `globset` 0.4 (walks that follow
  ignore rules), and `regex` at the `scryne-status` pin. `cargo audit` is
  clean.
- Daemon:
  - `git/mod.rs`: a bounded discovery walk (`discovery` settings: depth,
    directories, ms, excludes), repository rows, and stamp polling every
    2 s with a 60 s or 5 min sweep.
  - `git/parse.rs`: the porcelain v2, log and worktree formats.
  - `git/calls.rs`: status pages bound to an observation; diffs spooled to
    disk with length and digest, then fed under credit; log pages bound to
    a snapshot of the newest commit.
  - `search/`: a name index per root and the `search.text` job.
    `server/pump.rs` queues only what the window allows. `Control` gained
    `partial` and stop evidence.
- `scry`: `git repos|discover|refresh|status|diff|log|worktrees` and
  `search names|text`. Text search prints its operation ID first, streams
  hits, and cancels on `Ctrl+C`.
- Acceptance, A46 (`scryned/tests/git.rs`, `scry/tests/cli.rs`):
  - discovery bounds, excludes, symlinks, a root inside a repository,
    `stoppedIn`
  - status pages, filters, `historyLost`, truncation, polling, a merge
    conflict
  - diffs: head, index, worktree, range, deleted, renamed, binary,
    untracked, ignored; a patch larger than the window
  - log pages, `HEAD --not --remotes`, path, a refused option, a stale
    cursor; worktrees
  - name ranking, ignore rules, `truncated`, an unindexed root
  - text: globs, case, regex, the cap (`partial`), admission errors with
    no record, waiting for credit, `operation.cancel`, `stream.cancel`,
    disconnect
- Open:
  - Repository rows are not durable. IDs derive from root and segments and
    are rediscovered at start.
  - A repository above every root, and worktrees outside every root, are
    left out: a Location cannot name them.
  - `localOnly` means no remotes. `head` is the branch, or the oid when
    detached.
  - `stoppedIn` reports only the directory and time budgets, not depth.
  - Diffs are capped at `fileObservationBytes`. No diff limit key exists.
  - An unindexed root's refusal carries `rootIds` in its details. The
    protocol has no field for it.
  - Text search gives one hit per line with a byte column. Binary files,
    unreadable files and lines over 1 MiB are skipped and counted.
    `maxResults` above `searchResults` is refused, as is any search while
    draining.
  - Git runs in the daemon's environment, not the captured login one.
  - `Ctrl+C` in `scry search text` is not tested end to end. Cancellation
    is tested at the daemon.
- Tests: 38+3 protocol, 91 status, 23 client core, 67 scryned unit, 8
  attention, 11 connection, 2 daemon, 3 fidelity, 19 files, 8 git, 3
  screen, 5 shared state, 19 terminals, 12+10 scry. All eight `AGENTS.md`
  checks pass.

## Phase 12 - Routes

Goal: the same messages reach SSH, container and private WSS daemons.

### Tasks
- [x] SSH route: verified host, remote descriptor, forwarding or byte bridge.
- [x] `--podman` and `--docker`: one `exec` at login for the descriptor and
  token; then the published port, else the exec bridge. No SSH. A container
  image or script that starts `scryned` independently of the bridge.
- [x] Private WSS with the settings certificate or a provisioned pin; tests
  use a throwaway local CA.

### Acceptance criteria
- Phase 12 cells of the acceptance map pass against `sshd` on localhost and
  rootless Podman.

### Out of scope
- Browser route helpers.

### Risks / blockers
- `--docker` runs against `podman-docker`, which proves the command path, not
  Docker Engine.

### Evidence
- `scry`:
  - `profiles.rs`: routes `ssh`, `container` (engine, user, published port)
    and `wss`, each with a `trust`: a pin, PEM roots or the system's
    (`rustls-native-certs` 0.8, new; `cargo audit` is clean).
  - `native.rs`: TLS runs over TCP or a route helper's pipes. The helper's
    stderr is kept for errors, and the helper dies with the session.
  - `route.rs`: `login --ssh|--podman|--docker` runs `scry remote login`
    once, which reads the descriptor and runs `scryned token new`.
    Connections then run `scry remote bridge` through `ssh -T -a -x -e none`
    or `exec -i`, or go to `--published`. `--url --workspace [--ca|--pin]`
    reads the secret from stdin.
  - A profile is stored only after a session through its route
    initializes. A token minted but not stored is named for revocation.
  - The SSH bridge starts a missing daemon, as the local route does; a
    container bridge never does. Remote paths are sent as typed and must
    be absolute.
- `scripts/scryned-container.sh` runs `scryned serve` as the container's
  main process (`--init`, a state volume, published 7701 if asked).
- Acceptance (`scry/tests/routes.rs`). Every route runs a token issue and
  list, `root add`, `new`, `ls`, an attach with typing, a cut under the
  attachment (exit 1), the session still running, then `end`:
  - A03 local: the descriptor through a forwarder the test cuts.
  - A03 SSH: a throwaway `sshd`. A wrong host key is refused with nothing
    minted; a tampered pin fails at TLS; the bridge restarts a stopped
    daemon and `version` does not.
  - A03 Podman and `--docker` (`podman-docker`): the exec bridge and the
    published port, one exec minting each token.
  - A03 private WSS: a throwaway CA. Wrong CA, name, workspace and pin are
    refused before the token; a pin profile works; a cut route reconnects.
  - A10 helper loss: `ssh`, `podman` or `docker` killed under an attach.
- Ran here, none skipped: OpenSSH 10.2, rootless Podman,
  `debian:stable-slim` pulled. In CI, `ubuntu-latest` runs the containers
  (`--docker` on Docker Engine) and SSH if `sshd` is installed. macOS runs
  SSH and skips containers. Windows skips both and runs private WSS without
  sessions.
- Open:
  - The connection profile flag is `--connection`; `--profile` belongs to
    `new` (launch profile), so the two no longer share a clap ID.
  - The 10 s connect bound covers SSH authentication, so an SSH route needs
    keys or an agent, not a password prompt.
  - Remote paths from a Windows client, container recreation and Mac
    routes are tested in Phase 14.
- Tests: 38+3 protocol, 92 status, 23 client core, 67 scryned unit, 8
  attention, 11 connection, 2 daemon, 3 fidelity, 19 files, 8 git, 3
  screen, 5 shared state, 19 terminals, 17+10+6 scry. All eight `AGENTS.md`
  checks pass.

## Phase 13 - Availability and limit stress

Goal: the daemon stops safely and holds every limit under load.

### Tasks
- [x] `daemon.stop` and `daemon.retire` bound to the inspected revision; drain.
- [x] Enforce `daemonMemoryBytes`: one daemon-wide account that terminal
  state, checkpoints, connection queues, snapshots and worker buffers charge
  as they allocate. Over the budget, refuse new sessions, attaches and
  checkpoints with resource `daemonMemoryBytes` and shed slow viewers, never
  allocate past it. Today each `terminalStateBytes` is capped, the total is
  not.
- [x] Audit that every limit key is enforced and advertised; stress all of
  them together; admission errors, never truncation.

### Acceptance criteria
- Phase 13 cells of the acceptance map pass.
- With `daemonMemoryBytes` set low, sessions with full history fill it, the
  next create and attach are refused with that resource, running sessions
  keep working, and freeing a session admits a new one.

### Out of scope
- New limits not in the protocol table.

### Evidence
- Built:
  - `scryned/src/memory.rs`: byte accounts with charges released on
    drop. New work (screens, history grants, delta rings, checkpoint
    copies, snapshots, read and producer buffers) leaves a reserve of
    `min(limit/8, connectionQueueBytes)` free. Running traffic may use the
    reserve. Nothing passes the limit. Checkpoint copies also hold
    `checkpointBytesGlobal` until they are sent.
  - History grows only as far as memory grants it, before each read is
    parsed. Past the grant the oldest history goes.
  - The connection queue now counts stream bytes as well as events.
    Stream bytes may not use `controlReserveBytes`. A terminal viewer that
    does not fit is shed (`slow`), and a producer waits. Recovery parts
    are streamed, no longer held whole (Phase 10 Open).
  - Stop and retire (`dispatch.rs`, `ops::begin_checked`) compare the
    revision and the confirmed sessions under the journal lock, then set
    draining on admission. Stop ends sessions (hang up, kill after 3 s);
    retire exits once nothing runs; connections close with 1000.
    `terminal.end` works while draining. A panicking handler or session
    task is contained. `scry daemon stop|retire` added.
  - Fixed: a refused `requestsGlobal` slot was built and dropped, which
    freed a slot it never held (`then_some`), so the limit drifted.
- Acceptance:
  - A13: `availability.rs` (scryned)
    `every_bound_at_once_keeps_healthy_clients_working_and_leaks_nothing`
    (a file worker panics) and `a_panicking_session_task_takes_nothing_with_it`.
  - A21 idle, stop revision, drain race and retire:
    `an_idle_daemon_never_exits` (11 min on a paused clock),
    `stop_is_bound_to_the_inspected_revision_and_the_confirmed_sessions`,
    `the_drain_race_never_starts_an_unconfirmed_session` and
    `retire_drains_existing_work_refuses_new_work_and_exits_when_drained`.
  - A21 processes (`scry/tests/availability.rs`, Unix): SIGTERM, SIGKILL
    with a stale descriptor, a killed client, `daemon stop` whose record
    survives the exit, and a replacement that waits on the lock while the
    old daemon drains.
  - Memory criterion:
    `daemon_memory_refuses_new_sessions_and_attaches_and_frees_with_a_session`,
    and `reads_and_checkpoints_are_charged_before_they_are_made`.
- Limit audit: every key is advertised as configured (`initialize` returns
  `shared.limits`; `every_limit_key_is_advertised_as_configured` sets each
  one off its default). Not enforced before this phase: `daemonMemoryBytes`,
  `checkpointBytesGlobal`, `controlReserveBytes`, and
  `connectionQueueBytes` for stream bytes. Every refusal is an admission
  error; the only truncation left is the protocol's (`partial`, `truncated`).

| Key | Enforced in | Proof |
|---|---|---|
| textMessageBytes, jsonDepth, batchItems | `rpc::parse` via `limits.wire()` | `every_bound_at_once…`, `oversized_messages_close_before_parsing` |
| binaryPayloadBytes | `connection.rs` `binary` | `oversized_text_and_bad_frames_close` (default) |
| connections, unauthenticatedConnections, authAttemptsPerMinute | `server/mod.rs` | `connection_and_authentication_limits`, `every_bound_at_once…` |
| requestsPerConnection, requestsGlobal | `connection.rs` | `every_bound_at_once…` |
| requestsPerSecond, controlPerSecond | `connection.rs` | `request_and_control_rates` |
| requestIdHistory | `connection.rs` `RequestIds` | — |
| deadlineMaxMs, jobDeadlineMaxMs | `dispatch.rs`, `git/mod.rs` | `a_full_journal_refuses_before_any_effect`; job: — |
| subscriptionsPerConnection, subscriptionsGlobal | `state.rs` | `sync_needs_every_core_kind_live_and_limits_hold`, `every_bound_at_once…` |
| scopesPerConnection, scopesGlobal | `files/scopes.rs` | `a37_a_project_scope…`; global: — |
| eventHistoryBytes, eventHistoryMs | `state.rs` | `history_overflow_resyncs…`; ms: — |
| snapshotBytes, snapshotMs | `state.rs` | `expired_snapshots_stale_cursors…`; bytes: — |
| pageBytes, pageItems | `state.rs`, `workspace.rs`, `dispatch.rs`, `git/calls.rs` | `a_snapshot_pages_under_updates…` (items) |
| streamsPerConnection, streamsGlobal | `Streams::reserve` | `session_and_stream_limits_are_enforced`, `every_bound_at_once…` |
| streamWindowBytes | `streams.rs` | `frames_wait_for_credit_and_take_turns`, `every_bound_at_once…` |
| connectionQueueBytes, controlReserveBytes | `streams.rs` `Budget`, `state.rs` `Outlet` | `bulk_bytes_count_against_the_connection_queue…`, `a_slow_connection_resyncs…` |
| daemonMemoryBytes | `memory.rs`, charged across the daemon | `daemon_memory_refuses…`, `reads_and_checkpoints…`, `memory.rs` tests |
| sessions | `terminals/calls.rs` | `session_and_stream_limits_are_enforced`, `every_bound_at_once…` |
| terminalStateBytes, terminalScrollbackRows, checkpointScrollbackRows | `session.rs` | `the_state_budget_trims_history…`, `older_scrollback_pages…` |
| checkpointBytes, checkpointsPerSession | `session.rs` | per session: `every_bound_at_once…`; bytes: — |
| checkpointBytesGlobal | `memory.rs` | `a_checkpoint_holds_its_global_charge…`, `reads_and_checkpoints…` |
| terminalUpdateBytes | `session.rs`, client `Output` | `output_records_span_frames` (client) |
| terminalHistoryBytes, terminalHistoryMs | `session.rs` | `daemon_memory_refuses…` (bytes); ms: — |
| terminalInputBytes, terminalInputQueueBytes | `session.rs` | `input_out_of_order_or_beyond_credit_closes_the_connection` (default) |
| inputCreditCoalesceMs | nothing to enforce: the daemon never holds credit | — |
| clientHeldInputBytes | client `scry/src/terminal.rs` | — |
| fileChunkBytes, fileObservationBytes | `files/calls.rs`, `files/observe.rs` | `a_read_at_the_size_limit_hashes_the_file_once` |
| saveBytes, uploadsPerConnection, stagingBytes | `files/uploads.rs` | `uploads_verify_bound_and_expire`, `a09_…` |
| activeOperations, operationRecords | `journal.rs` | `a_full_journal_refuses_before_any_record` |
| operationRecoveryBytes | `files/mod.rs` | `a30_recovery_capacity_is_reserved_before_admission` |
| operationRetentionMs | `journal.rs`, settings | `overrides_obey_the_fixed_bounds`, `defaults_and_refusals` |
| exitHistoryBytes, exitHistoryMs | `terminals/mod.rs` | `exits_are_kept_evicted_oldest_first…`; ms: — |
| gitConcurrency, gitStatusEntries, gitSlowMs | `git/mod.rs` | `status_pages_filters_and_rows…` (entries); others: — |
| discoveryDepth, discoveryDirectories, discoveryMs | `git/mod.rs` | `discovery_walks_a_root_within_its_bounds…` (via settings) |
| searchResults, searchNamesIndexEntries | `search/` | `text_search_streams_hits…`, `name_search_ranks…` |
| credentials | `credentials.rs` | `tokens_authenticate_until_revoked…` |
| sharedRows | `workspace.rs` | `the_wire_limits_lack_no_key`; bound: — |

- Open:
  - Rows marked "—" are enforced in code but have no test at a configured
    bound.
  - Shared rows and event history are bounded by `sharedRows` and
    `eventHistoryBytes` but not charged to daemon memory. A checkpoint's
    encode buffer exists briefly before it is admitted.
  - When daemon memory is full, a new client cannot sync, because a
    snapshot is new work.
  - An attach from the same connection drops that connection's earlier
    attachment before admission, so a refused attach loses it (Phase 06
    order).
  - After SIGTERM, sessions are `lost` at the next start.
  - Most Phase 13 tests came after the implementation; only the
    `request_slot` fix was test-first.
  - The code came before most of these tests; the slot fix was red first.
- Tests: 38+3 protocol, 92 status, 23 client core, 71 scryned unit, 8
  attention, 9 availability, 11 connection, 2 daemon, 3 fidelity, 19
  files, 8 git, 3 screen, 5 shared state, 19 terminals, 17+5+10+6 scry.
  All eight `AGENTS.md` checks pass, and `cargo test --workspace` passed
  twice.

## Phase 14 - Platform acceptance

Goal: macOS and Linux arm64 pass their rows, and Windows passes its manual
test.

### Tasks
- [x] Extend `docs/platform-testing.md` with the macOS row script and the
  Windows manual test of spec R5.2, including installing an agent CLI.
- [!] Developer: on the Mac mini, run the macOS rows and the "Developer"
  cells for macOS, including Mac → Ubuntu SSH and Mac → Podman. M1–M9 pass;
  awaiting M10–M13.
- [ ] Developer (optional): on the MacBook Air, the laptop steps A1–A5
  (lid-closed sleep on battery, slower hardware). 013 can close without
  them; unrun, they are evidence gaps.
- [x] Developer: run the Linux arm64 rows against `scryned` in Podman on the
  Mac mini.
- [!] Developer: run the Windows manual test, plus `scry` on Windows against
  the Ubuntu and Mac daemons over SSH and private WSS. Awaiting developer
  evidence.

### Acceptance criteria
- Results recorded per host; each row not run is listed as an evidence gap.

### Risks / blockers
- Developer runs all native checks; WSL does not count.

### Evidence
- `docs/platform-testing.md`, "Phase 14: platform acceptance": macOS steps
  M1–M13 (tests, smoke, rows, reboot, sign-out, launchd agent,
  case-sensitive APFS), Linux arm64 L1–L7, Ubuntu A21 U1–U3, and the
  Windows manual test W01–W22 (Git, Microsoft Edit, OpenSSH and Claude Code
  installed; SSH and private WSS to Ubuntu and the Mac).
- `scripts/macos-rows.sh` (bash, as `smoke.sh`): local, `--ssh` and
  `--podman` routes, 13 sections, `--manual` for live programs and sleep.
  Isolated client and file token store; removes only what it made.
  `scripts/linux-in-container.sh` builds and tests Linux binaries in a
  `rust:1` container as a non-root user; on the Mac mini they are arm64.
- Dry-checked on Linux: `sh -n`, `bash -n` and `shellcheck` clean; every
  `scry` and `scryned` command and flag in the doc and scripts matches
  `--help`. `macos-rows.sh` passed local (79 checks), `--podman` exec (52)
  and published (49) against an x86-64 container, and `--ssh` through a
  stand-in `ssh` (59). `linux-in-container.sh --test`: 352 tests passed;
  its binaries ran in `debian:stable-slim`. The W21 certificate, `--ca`,
  `--pin` and refusals ran here. Unrun: macOS-only branches, `--manual`,
  every PowerShell step.
- The developer records results in
  [Phase 14 results](../docs/platform-testing.md#phase-14-results), with a
  one-line summary per host here.
- Mac mini at `97d8430`: M1 (351 tests), M2 smoke, M3–M6 local rows (92
  checks, 1 skipped; a 16-minute sleep), M7 and M8 over SSH to Ubuntu
  26.04 (69 checks, 2 skipped; a 41-minute sleep) and M9 pass; M10–M13
  pending.
- Linux arm64 (Podman on the Mac mini) at `97d8430`: L1 (354 tests) and
  L2–L6 pass; L7 is a gap (no native arm64 Linux host).
- Windows 11 Pro (build 26200) at `c3543d3`: the native `AGENTS.md` checks
  (332 tests), W01 (`smoke.ps1 -Prereqs`, 12 checks, with `res@tardis`),
  W02 (`smoke.ps1 -Manual`, 21 checks), W05 and W19 (to `res@tardis`, Ubuntu
  26.04.1, CI binaries from `c3543d3`) pass, W19 with the `scry edit`
  bug; W07 failed on Ctrl+C. Both bugs are fixed below. On the fixed
  build (334 tests), W07's Ctrl+C and long `scry edit`s, local and over
  SSH to `res@tardis`, and W02 (`smoke.ps1 -Manual`, 21 checks) pass.
  W03, W04, W06, W09, W10, W17, W20
  and W21 are recorded as gaps, covered by W02, W19 or Windows CI; W08,
  W11–W16 and W18 pending.
- Fixed during the Mac mini runs: the emulator keeps a tab in the blank cell
  it started from, and `screen-v1` rows carried it as text, so `scry attach`
  wrote a raw tab and `ls` columns shifted and kept stale characters (seen
  in L5). Tab cells now encode as blanks
  (`a_tab_leaves_blank_cells_and_no_control_character`).
- Fixed after the Mac mini runs (not yet rerun on a Mac):
  - `ending_reaches_every_process_the_session_started` failed once in M1:
    `killpg` gave `EPERM`. XNU refuses a group none of whose processes can
    take the signal and counts exited, unreaped ones; Linux signals them.
    `scry end` in that window could report an I/O error. On macOS an
    `EPERM` now succeeds when no process of the group is alive
    (`proc_listpgrppids`, `SZOMB`). Test
    `ending_a_group_whose_processes_have_all_exited_succeeds` leaves the
    leader unreaped with `waitid(WNOWAIT)`; it should fail on macOS without
    the fix (passes on Linux either way; the macOS code was linted for
    `aarch64-apple-darwin` here, not run).
  - Revoking the token in use gave an unknown outcome (exit 3, close 1008):
    the close reached the connection before the reply. The revoking
    connection now stops reading, sends its replies, then closes; the
    token's other connections close at once
    (`revoking_the_token_in_use_answers_before_closing`, red before; CLI
    `login_tokens_and_operations` revokes its own profile's token, exit 0).
  - `$EDITOR` was split on whitespace, so a path with spaces failed. A value
    naming an existing file is now the program; otherwise a Unix shell runs
    it, as Git does, and Windows splits it outside double quotes. CLI
    `files_stat_list_read_put_watch_and_edit` runs an editor in `my
    editors/`, named whole and quoted with an argument (red before); unit
    `a_windows_editor_setting_splits_outside_double_quotes`.
- Fixed during the Windows runs (W07 and the W19 edit pass on the fixed
  build):
  - Ctrl+C did not reach programs in a Windows session (W07: `ping -t`
    kept running). `scryned start` launches the daemon with
    `CREATE_NEW_PROCESS_GROUP`, which turns Ctrl+C off in the new process
    as `SetConsoleCtrlHandler(NULL, TRUE)` does, and child processes
    inherit that, so every session program ignored the `CTRL_C_EVENT`
    ConPTY raises for the 0x03 `scry attach` sends. PowerShell's prompt
    still saw Ctrl+C as a key. CI's tests did not start the daemon through
    the detached launch. The detached daemon now calls
    `SetConsoleCtrlHandler(NULL, FALSE)` (`platform/windows/launch.rs`
    `detach_self`); it has no console, so only its sessions' programs
    see Ctrl+C. Test `ctrl_c_stops_a_program_in_a_session_of_a_started_daemon`
    (`crates/scry/tests/started.rs`, red before) starts the daemon with
    `scryned start`, runs `ping -t` and sends 0x03 through `scry attach`.
  - `scry edit` lost its connection when the editor stayed open more than
    30 seconds (W19): it ran the editor with a blocking
    `std::process::Command::status()` on `scry`'s current-thread runtime,
    so no pings went out, and the daemon closes a connection with no ping
    for 30 seconds. The save failed and the copy was kept. Any route; the
    tests used editors that return at once. Over SSH on Windows the
    bridge's `ssh.exe` exiting also set the console back to code page 437
    under the open editor. The connection now closes before the editor
    runs and a new one saves; the save is still conditional on the
    revision read. Test
    `an_edit_saves_over_a_new_connection_once_the_editor_quits` (red
    before) cuts the connection through a proxy while its editor waits.
- Open:
  - `scry new --profile <launch profile>` works since the global flag became
    `--connection` (`new_by_launch_profile_beside_a_connection_profile`);
    the rows still create sessions by argv.
  - CI builds no Linux arm64 binaries (L1 builds them).
  - No Phase 14 task names Ubuntu A21 (U1–U3). Gaps unless run: arm64
    A21 (L7); on Windows, links, save failures, sleep, daemon kill and
    retire, and a Linux client (W22). `scripts\windows-rows.ps1` now
    checks junctions, a denied directory, a file held open, daemon kill,
    stop and retire on Windows; its results are not recorded yet.
  - Fixed: on Windows the detached daemon inherited every inheritable
    handle of the process that ran `scryned start` (or the `scry` that
    started it), not only the standard handles `spawn_detached` used to
    make non-inheritable. A pipe passed through, such as a script's output
    when `powershell -File script.ps1 | ...` or `> file` runs `scryned
    start`, stayed open until the daemon exited, so its reader waited.
    Found with `windows-rows.ps1 -Restart start`, which leaves its daemon
    running. `spawn_detached` now calls `CreateProcessW` with a
    `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` holding only the NUL handle it
    gives as all three standard handles (std's `raw_attribute` is
    unstable). Test `the_daemon_keeps_no_pipe_its_launcher_was_given`
    (`app/crates/scry/tests/started.rs`) failed before the change.
  - The same on Unix, for a descriptor without close-on-exec that the
    process running `scryned start` inherited: a pipe a shell opened as
    `9>&1`, a make jobserver's, a CI runner's. std closes only its own.
    `smoke.sh` and `macos-rows.sh` start the daemon so, and on Ubuntu with
    the CI binaries of c3543d3 the pipe stayed open (the only new failure
    in either script). The detached child now marks every descriptor above
    2 close-on-exec before exec (`close_range` with `CLOSE_RANGE_CLOEXEC`
    on Linux 5.11 and later, otherwise `fcntl` up to `getdtablesize`), in
    `platform/unix/launch.rs`, for both the plain and the `systemd-run`
    launch. The same test, now on every platform, starts the daemon from
    `sh -c 'exec scryned start 9>&1 ...'`. CI passes it on Ubuntu and
    macOS (run 46898170999).
  - Fixed: `scry new` found no root for another spelling of a root's
    directory, where the file commands did: it matched the path as given,
    and they also try it canonicalized. CI's Windows temp directory is an
    8.3 name (`C:\Users\RUNNER~1\...`), which `root add` canonicalizes, so
    `ctrl_c_stops_a_program_in_a_session_of_a_started_daemon` failed there
    (run 46898170999); on macOS `scry new` in `/tmp/...` failed the same
    way for a root added as `/private/tmp/...`. `scry new` now locates its
    directory as the file commands do. Test
    `new_finds_the_root_of_another_spelling_of_its_directory` (a link on
    Unix, other case on Windows; red before).

## Phase 15 - Conformance and close-out

Goal: independent clients agree with `scry`, and 013 is evidenced.

### Tasks
- [x] A fresh subagent given only `docs/scryned-protocol.md` writes the
  TypeScript light client on Node; compare its A04 observations with `scry`.
- [x] A Node host of the WASM core connects, synchronizes, attaches, sends
  input and resolves a save conflict against a real daemon.
- [x] Mark each covered gap in the 012 gap register with evidence.
- [x] Remove "Removed behavior" and other GPUI comparisons from `docs/` and
  the design page.

### Acceptance criteria
- A04 passes; both acceptance tables show a pass or a recorded evidence gap
  for every cell.

### Out of scope
- Real browser and phone clients.

### Evidence
- TypeScript client (`app/node/light-client`, 1,700 lines, Node 24, no
  npm packages): a fresh subagent wrote it seeing only a copy of the protocol
  reference, a throwaway CA, a token and the URL of an isolated daemon.
- `scripts/node-clients.py` starts an isolated daemon with a private WSS
  listener, runs the client and the same A04 steps through `scry`, and
  compares them. All 19 comparisons agree: protocol and workspace, roots,
  create, rows, cursor and row-0 attributes (bold red, `#0a141e`, wide
  `漢字`) at first attach, after input and on reattach, no refused input,
  stat, read, save, stale save as a conflict, missing file as `notFound`,
  end. Only the client checked unknown method and field, reconnect on the
  same incarnation, `operation.get` and the title.
- Findings:
  - Daemon: checkpoint data reached the client before the `terminal.attach`
    reply, against "a response introducing it precedes its data". `scry`
    and the client buffered it; the WASM host waited forever. A download
    stream now sends only once the reply introducing it is queued
    (`a_response_introduces_the_download_streams_it_describes`); the files,
    terminals, git and attention test clients assert the order (5 failed
    before).
  - Protocol reference, unclear to the author and fixed: input credit
    starts at `terminalInputQueueBytes` with no event (the walkthrough
    showed one); the window is `streamWindowBytes`; an unbounded stream
    ends with a final-flag frame; standard errors carry no `data`; the
    first ping is due 10 s after initialize, and the daemon closes with
    1008; a WebSocket API client cannot close with 1002 or 1008, nor see an
    HTTP 429; cold start named a `scope` the initialize result lacks; which
    error replies to a mutation admitted nothing.
  - The last one changed code: `-32603` or a `queryOperation` retry rule
    leaves a mutation's outcome open (`pending::may_have_run`); `scry` and
    the light client keep the record and report it unknown
    (`only_internal_errors_and_lookup_rules_leave_a_mutation_open`,
    `a_save_refused_with_a_lookup_rule_keeps_its_record`).
- WASM: `scryne-client` builds a `cdylib` with no imports. `light.rs`
  drives a whole light client from host events (9 tests); `wasm.rs` exports
  it over linear memory. `app/node/wasm-host.mjs` (WebSocket, timers,
  pending-save files) connected, synchronized, attached, typed, and resolved
  a conflict by keeping the user's text, leaving no record.
  `node-clients.py wasm` reruns it.
- Gap register: G01–G07, G11, T1–T3, T5–T7, T10, T12, T15 and D01 `[x]`;
  G08, T11, T13, T14 for the daemon and core; I13, T8 and T9 pending
  developer evidence; G09, G10, T4 and V01 stay with the client spec.
- `docs/`: the "Removed behavior" box and GPUI comparisons are gone;
  `handoff.md` describes the current workspace.
- Tests: 371 passed. All eight `AGENTS.md` checks pass; `cargo audit`
  reports no advisories.
- Commits: 09b0586 (stream order), 9570c39 (open outcomes), 5971c90
  (light client and WASM host), b84124b (docs), 0167539 (A04 and the protocol
  reference).
