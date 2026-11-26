# Plan 013-scryned

Spec: [013-scryned-spec.md](013-scryned-spec.md). Decisions:
[questions 06](013-scryned-questions-06.md) and
[questions 07](013-scryned-questions-07.md).

Status: not started. Every phase ends with the `AGENTS.md` verification passing.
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
| A03 | 12 | Local, SSH to localhost, Podman, `--docker` through `podman-docker`, private WSS: bootstrap, token, list, attach, end, route loss | Mac → Ubuntu SSH, Mac → Podman on the Mac, Windows → Ubuntu and Mac: 14. Docker Engine: gap |
| A04 | 15 | TypeScript client vs `scry` | — |
| A05 | 05 | Descriptor owner and mode, stale descriptor, wrong key or workspace | macOS modes: 14. Windows DACL: CI test |
| A06 | 05 | Allowed, disallowed, null and absent Origin; token always required | Real browser page: client spec |
| A07 | 05 | Lost issue, revoke, connection close per token | Client drafts: client spec |
| A08 | 03, 05 | Parser rules (03); dispatch and close rules (05) | — |
| A09 | 07, 10 | Download and input streams (07); upload mismatch (10) | — |
| A10 | 05, 12 | Initialize, ping and close bounds on a test clock (05); helper loss (12) | Sleep and wake on the Mac: 14 |
| A11 | 05, 07, 10 | As rewritten in Phase 02: lookup before retry, retained-record dedup, no client replay; for `credential.issue` (05), `terminal.create` (07), `file.save` (10) | — |
| A12 | 05 | Cancel, deadline, ack, full journal | — |
| A13 | each, 13 | Each phase bounds its own allocators; 13 stresses all and panics a worker | — |
| A14 | 06 | Paged snapshot under updates, stale cursor, history overflow | — |
| A15–A18 | 07 | All observations | — |
| A19 | 07 | Recordings in `crates/scryned/tests/recordings`, malformed update, double disconnect | Live vim, less and agent CLIs: 08, 14 |
| A20 | 07, 09 | Exit, retention and eviction at scaled-down limits (07); attention (09) | — |
| A21 | 13 | Idle daemon, client and daemon kill, SIGTERM, stop revision, drain race, retire lock | Reboot, sign-out, systemd and launchd: 14 |
| A22 | 09 | Shared attention, competing acks, client-free monitoring | Client layout: client spec |
| A23 | 10 | File service | Client cache: client spec |
| A24, A28, A34 | 10 | Daemon conditional save, `unchanged` after byte compare, create-if-absent restore | Merge and close UI: client spec |
| A25, A26, A29, A35 | 10 | All observations | APFS: 14 |
| A30 | 10 | Failures injected through the storage and filesystem adapters | Real full disk: gap |
| A37 | 10 | Scope resolution, percent escapes, symlink confinement on handles | Link navigation: client spec |
| A46 | 11 | Git reads, name and text search, cancel, disconnect, large output | Mutating extensions: outside 013 |

| Environment | Evidence | Phase |
| --- | --- | --- |
| Ubuntu x86-64 (this machine) | Every automated cell; CI `ubuntu-latest` | each |
| Linux arm64 | `scryned` in Podman on the M4 Mac mini | 14 |
| macOS (M4 Mac mini, MacBook Air) | CI `macos-latest`; developer rows | 08, 14 |
| Windows (dual-boot x86-64) | CI `windows-latest`; smoke (08); manual test (14) | 08, 14 |
| Podman on Ubuntu and on the Mac | Automated (12); Mac by the developer (14) | 12, 14 |

## Phase 01 - Workspace reset

Goal: the workspace holds only code that moves forward to 0.2.

### Tasks
- [ ] Make `app/Cargo.toml` a virtual workspace. Remove the GPUI app (`src/`,
  its binaries, assets, scripts and GPUI-only dependencies and lints).
- [ ] Remove the 0.1 wire: envelope, 0.1 messages, `scryne-client` 0.1 state,
  `scryne-transport` links, 0.1 `scry` and their tests.
- [ ] Keep reusable parts building: `scryne-status`, the terminal model
  (`crates/scryned/src/term`), PTY and process code, terminal recordings, and
  the detached launcher moved into `scryned`.
- [ ] Update `AGENTS.md`: verification commands without `--features trial`,
  and the float-cast rule for the crates that remain.

### Acceptance criteria
- Verification passes with only the kept crates, including `cargo audit`.
- No GPUI or 0.1 wire code remains in the tree.

### Out of scope
- Any 0.2 behavior.

### Risks / blockers
- Stop if the developer's tag does not exist on the commit before removal.

## Phase 02 - Contract corrections

Goal: the protocol reference is consistent before any type or fixture is
generated from it.

### Tasks
- [ ] Input: credit is flow control only and returns when a frame is
  consumed, written or refused; add `event.inputDelivered {attachmentId,
  offset, length}`, coalesced within `inputCreditCoalesceMs`; fix the wire
  example.
- [ ] Saves: replace follows a final link to a target inside a registered
  root and refuses otherwise; create never follows a link; writers serialize
  on the resolved native target.
- [ ] Light save: the pending-save record and refused-storage behavior of
  spec R2.1 replace "needs no recovery store".
- [ ] Ranged reads: one whole-file hash per read; later ranges check length,
  modified time, change time and `nativeId`; the client verifies the digest.
- [ ] Private WSS: certificate and key files named in daemon settings.
- [ ] Session row `projectId: Id|null`; one name, `operation.ack`, everywhere.
- [ ] Make `WatchRule` self-contained: enums, bounds, regex dialect, matching
  and reset. Define focus aggregation across clients and its cleanup.
- [ ] Bound request-ID history per connection and total control-message work
  (credit, finish, focus, ping).
- [ ] Rewrite A11 in the 012 matrix around client no-replay and retained-record
  deduplication; scope A46 to core Git and search.

### Acceptance criteria
- `docs/scryned-protocol.md` and `docs/daemon-architecture.md` agree with each
  other and with the spec.
- Each corrected rule has a wire example or a named Phase 03 fixture.

### Out of scope
- Code.

### Risks / blockers
- A correction that would change an accepted product decision stops the run.

## Phase 03 - Protocol crate

Goal: an I/O-free `scryne-protocol` holds every 0.2 type and codec.

### Tasks
- [ ] JSON-RPC 2.0 envelopes, batches, error codes and data, with depth and
  size bounds.
- [ ] Shared types: `Id`, `U64` as decimal strings, `Revision`, `Digest`,
  `Location`, `FileRef`, rows, mutation fields and page fields.
- [ ] The 16-byte binary frame codec and stream descriptors.
- [ ] The limit table as one typed structure with defaults.
- [ ] Golden tests from every wire example in `docs/scryned-protocol.md`,
  including the 3037-byte checkpoint fixture and its SHA-256, plus the
  fixtures Phase 02 names.
- [ ] Build check for `wasm32-unknown-unknown`.

### Acceptance criteria
- Every documented example decodes and re-encodes to equal JSON.
- A08's parser cases fail with the documented error.

### Out of scope
- Sockets, method behavior.

### Risks / blockers
- Duplicate-key rejection may need a custom deserializer; `serde_json` accepts
  duplicates by default.

## Phase 04 - Platform adapters and CI

Goal: platform-specific behavior sits behind interfaces, and every push is
checked on all three operating systems.

### Tasks
- [ ] Interfaces for PTY and process groups, protected storage, filesystem
  (handles, atomic publish, no-replace create, link resolution) and launcher.
- [ ] Move the Unix PTY, process and launcher code behind them with its tests.
- [ ] Windows implementations: ConPTY on blocking threads, job objects that do
  not tie the daemon to its launcher, DACL-protected storage, detached launch.
- [ ] Windows compile check on Linux (`x86_64-pc-windows-gnu`, MinGW-w64),
  added to `AGENTS.md` verification.
- [ ] `.github/workflows/` workflow: the `AGENTS.md` verification on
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

## Phase 05 - Connection, credentials and operations

Goal: `scry` logs in over WSS, and every mutation has a durable outcome.

### Tasks
- [ ] Daemon listener on `tokio`, `tokio-tungstenite` and `rustls` with the
  `ring` provider; `rcgen` ECDSA certificate, protected endpoint descriptor,
  `scryne.rpc` subprotocol, Origin allowlist, extra listen addresses from
  settings, heartbeat. Record each crate and its reason in `app/Cargo.toml`.
- [ ] `connection.initialize` with version negotiation and limits.
- [ ] Operation journal: admission before side effects, deduplication,
  24-hour retention, `operation.get/cancel/ack`, unknown outcomes.
- [ ] Credential store with verifiers, `scryned token new/list/revoke`,
  `credential.issue/list/revoke` as journaled mutations; revocation closes
  connections.
- [ ] Client core: connection state machine, backoff, heartbeat, several
  daemons keyed by workspace, pending-operation records through a storage
  trait with lookup before retry. No I/O; `wasm32` build stays green.
- [ ] Native host adapter: sockets, clock, OS credential store, descriptor pin.
- [ ] `scry` starts a missing local daemon through the launcher.
- [ ] `scry login`, `use`, `version`, `token issue/list/revoke`,
  `op get/cancel/ack`; exit status for success, failure with no effect and
  unknown outcome.
- [ ] Enforce and advertise the connection, request and operation limits.

### Acceptance criteria
- Phase 05 cells of the acceptance map pass.

### Out of scope
- Routes other than local (Phase 12).

### Risks / blockers
- Largest phase; stop and report if it outgrows this list rather than split it
  silently.

## Phase 06 - Shared state and workspace metadata

Goal: clients see one synchronized state of roots, projects and profiles.

### Tasks
- [ ] `state.subscribe/page/ready`, `event.state`, `event.resyncRequired`,
  snapshot and event-history limits.
- [ ] Roots, projects and session membership with revisions, including
  orphaned sessions.
- [ ] `profile.list` and `daemon.settings` from the settings file, with the
  captured login environment.
- [ ] Client core sync.
- [ ] `scry daemon inspect`, `project` and `root` commands.

### Acceptance criteria
- Phase 06 cells of the acceptance map pass.

### Out of scope
- Session and attention services (Phases 07, 09).

### Risks / blockers
- Sync tests may use synthetic session rows; they do not count as Phase 07
  evidence.

## Phase 07 - Terminals

Goal: sessions run, attach and hand off control through 0.2.

### Tasks
- [ ] `terminal.create` by launch profile or argv; resume, rename, clear, end,
  remove and exit retention.
- [ ] `screen-v1` checkpoints and updates from the terminal model; scrollback
  paging; colour and size query replies.
- [ ] Input streams with `event.inputDelivered` and `event.inputRefused`,
  five-second leases, generations, `held` refusal, `terminal.takeControl`,
  resize by the holder.
- [ ] Stream scheduler with credit and slow-client shedding.
- [ ] Client core: terminal reconstruction and input control; uncertain input
  reported, never resent.
- [ ] `scry ls`, `new`, `attach` (with `Ctrl+]`), `resume`, `rename`, `end`,
  `remove`.
- [ ] Enforce terminal, stream and input limits.

### Acceptance criteria
- Phase 07 cells of the acceptance map pass, including refusal → takeover →
  new input, more than a window of refused bytes, short PTY writes, and loss
  between delivery and report.

### Out of scope
- Attention from terminal output (Phase 09).

## Phase 08 - Native smoke gate

Goal: the slice so far runs on a Mac and on Windows before more services are
built on it.

### Tasks
- [ ] Write `docs/platform-testing.md`: install prerequisites per OS (CI
  binaries or a source build), and a smoke script: start the daemon, connect,
  launch, type, resize, exit the client, reattach, end.
- [ ] Developer: push, record the first CI run, fix failures.
- [ ] Developer: run the smoke script on the M4 Mac mini and on Windows and
  record host, build and result here.

### Acceptance criteria
- CI is green on all three runners; both smoke runs recorded as passing, or
  failures fixed and rerun.

### Out of scope
- The full Windows manual test (Phase 14).

### Risks / blockers
- `implement-spec` stops here until the developer records results. WSL does
  not count as Windows.

## Phase 09 - Attention

Goal: attention lives in the daemon and every client sees it.

### Tasks
- [ ] Attention rows from `scryne-status`, plus OSC 9, OSC 777 `notify`, OSC 99
  and OSC 9;4; `WatchRule` patterns; actions bound to revisions;
  `session.report`; `terminal.focus` with the Phase 02 aggregation.
- [ ] `scry inbox`, `read`, `dismiss`, `clear`, `report`.

### Acceptance criteria
- Phase 09 cells of the acceptance map pass; each notification sequence has a
  parser test.

### Out of scope
- Push notifications to suspended clients.

### Risks / blockers
- Focus suppression needs a two-client test.

## Phase 10 - Files and read scopes

Goal: files are read, watched and saved with conditional revisions.

### Tasks
- [ ] `file.locate/stat/list`, ranged conditional reads, watches.
- [ ] Uploads and `file.save` in replace and create mode with link and alias
  handling, retained recovery and admission limits.
- [ ] `scope.open/resolve/close` and scoped reads.
- [ ] Client core: the `light` whole-file save with its pending-save record
  and side-by-side conflict.
- [ ] `scry stat`, `ls-files`, `cat`, `get`, `put --rev`, `put --create`,
  `watch` and `edit` (`$VISUAL`/`$EDITOR`, keeps the copy on conflict).

### Acceptance criteria
- Phase 10 cells of the acceptance map pass, including two roots addressing
  one file, case aliases and retargeting a link during save.
- Bytes hashed for a ranged read at the size limit are measured and recorded.

### Out of scope
- `file.mkdir/rename/delete` and `file.snapshot-v1`.

## Phase 11 - Git and search

Goal: repository reads and search run as daemon services.

### Tasks
- [ ] Repository discovery and rows; `git.status/diff/log/worktrees`.
- [ ] Name search and text search jobs with output streams and cancellation.
- [ ] `scry git` and `scry search` commands.

### Acceptance criteria
- Phase 11 cells of the acceptance map pass.

### Out of scope
- `git.write-v1` and other extensions.

## Phase 12 - Routes

Goal: the same messages reach SSH, container and private WSS daemons.

### Tasks
- [ ] SSH route: verified host, remote descriptor, forwarding or byte bridge.
- [ ] `--podman` and `--docker`: one `exec` at login for the descriptor and
  token; then the published port, else the exec bridge. No SSH. A container
  image or script that starts `scryned` independently of the bridge.
- [ ] Private WSS with the settings certificate or a provisioned pin; tests
  use a throwaway local CA.

### Acceptance criteria
- Phase 12 cells of the acceptance map pass against `sshd` on localhost and
  rootless Podman.

### Out of scope
- Browser route helpers.

### Risks / blockers
- `--docker` runs against `podman-docker`, which proves the command path, not
  Docker Engine.

## Phase 13 - Availability and limit stress

Goal: the daemon stops safely and holds every limit under load.

### Tasks
- [ ] `daemon.stop` and `daemon.retire` bound to the inspected revision; drain.
- [ ] Audit that every limit key is enforced and advertised; stress all of
  them together; admission errors, never truncation.

### Acceptance criteria
- Phase 13 cells of the acceptance map pass.

### Out of scope
- New limits not in the protocol table.

## Phase 14 - Platform acceptance

Goal: macOS and Linux arm64 pass their rows, and Windows passes its manual
test.

### Tasks
- [ ] Extend `docs/platform-testing.md` with the macOS row script and the
  Windows manual test of spec R5.2, including installing an agent CLI.
- [ ] Developer: on the Mac mini and MacBook Air, run the macOS rows and the
  "Developer" cells for macOS, including Mac → Ubuntu SSH and Mac → Podman.
- [ ] Developer: run the Linux arm64 rows against `scryned` in Podman on the
  Mac mini.
- [ ] Developer: run the Windows manual test, plus `scry` on Windows against
  the Ubuntu and Mac daemons over SSH and private WSS.

### Acceptance criteria
- Results recorded per host; each row not run is listed as an evidence gap.

### Risks / blockers
- Developer runs all native checks; WSL does not count.

## Phase 15 - Conformance and close-out

Goal: independent clients agree with `scry`, and 013 is evidenced.

### Tasks
- [ ] A fresh subagent given only `docs/scryned-protocol.md` writes the
  TypeScript light client on Node; compare its A04 observations with `scry`.
- [ ] A Node host of the WASM core connects, synchronizes, attaches, sends
  input and resolves a save conflict against a real daemon.
- [ ] Mark each covered gap in the 012 gap register with evidence.
- [ ] Remove "Removed behavior" and other GPUI comparisons from `docs/` and
  the design page.

### Acceptance criteria
- A04 passes; both acceptance tables show a pass or a recorded evidence gap
  for every cell.

### Out of scope
- Real browser and phone clients.
