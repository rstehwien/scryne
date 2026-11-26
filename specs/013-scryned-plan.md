# Plan 013-scryned

Spec: [013-scryned-spec.md](013-scryned-spec.md).

Status: not started. Every phase ends with the `AGENTS.md` verification passing.
Acceptance rows are from the
[012 matrix](012-scryned-design-final-review.md#behavioral-acceptance-matrix).
Client editing and preview rows (A24, A27, A28, A31–A34, A36–A45) belong to 014.

Prose words per phase: 157 / 134 / 167 / 95 / 134 / 96 / 103 / 58 / 83 / 52 / 79 / 83.

## Gaps

- The GPUI app is the workspace root package (`app/Cargo.toml:1-15`); R4 needs
  a virtual workspace manifest.
- `AGENTS.md:11-12` runs Clippy and tests with `--features trial`, a GPUI
  feature, and its float-cast exception names the GPUI file `app/src/convert.rs`.
- No crate has Windows code: `crates/scryned/src/pty.rs:78-134` covers Linux
  and other Unix only (R1.4).
- No WebSocket, TLS or JSON-RPC dependency exists. 0.1 uses a private framed
  envelope (`crates/scryne-protocol/src/envelope.rs`).

## Phase 01 - Workspace reset

Goal: the workspace holds only code that moves forward to 0.2.

### Tasks
- [ ] Developer: tag the current commit as the last GPUI and protocol 0.1 state.
- [ ] Make `app/Cargo.toml` a virtual workspace. Remove the GPUI app (`src/`,
  its binaries, assets, scripts and GPUI-only dependencies and lints).
- [ ] Remove the 0.1 wire: envelope, 0.1 messages, `scryne-client` 0.1 state,
  `scryne-transport` links, 0.1 `scry` and their tests.
- [ ] Keep reusable parts building: `scryne-status`, the terminal model
  (`crates/scryned/src/term`), PTY and process code, terminal recordings.
- [ ] Update `AGENTS.md`: verification commands without `--features trial`,
  and the float-cast rule for the crates that remain.

### Acceptance criteria
- `cargo` verification passes with only the kept crates.
- No GPUI or 0.1 wire code remains in the tree.

### Out of scope
- Any 0.2 behavior.

### Risks / blockers
- The tag must exist before the removal lands.

## Phase 02 - Protocol crate

Goal: an I/O-free `scryne-protocol` holds every 0.2 type and codec.

### Tasks
- [ ] JSON-RPC 2.0 envelopes, batches, error codes and data, with depth and
  size bounds.
- [ ] Shared types: `Id`, `U64` as decimal strings, `Revision`, `Digest`,
  `Location`, `FileRef`, rows, mutation fields and page fields.
- [ ] The 16-byte binary frame codec and stream descriptors.
- [ ] The limit table as one typed structure with defaults.
- [ ] Golden tests from every wire example in `docs/scryned-protocol.md`,
  including the 3037-byte checkpoint fixture and its SHA-256.
- [ ] Build check for `wasm32-unknown-unknown`.

### Acceptance criteria
- Every documented example decodes and re-encodes to equal JSON.
- Oversized, deep or malformed input fails with the documented error.

### Out of scope
- Sockets, method behavior.

## Phase 03 - Connection slice

Goal: `scry` logs in to a local daemon over WSS and manages tokens.

### Tasks
- [ ] Daemon listener: generated ECDSA key and certificate, protected endpoint
  descriptor, `scryne.rpc` subprotocol, Origin allowlist, extra listen
  addresses from settings, heartbeat.
- [ ] Credential store with verifiers and `scryned token new/list/revoke`;
  `credential.issue/list/revoke`; revocation closes connections.
- [ ] `connection.initialize` with version negotiation and limits.
- [ ] Client core: connection state machine, backoff, heartbeat and several
  daemons keyed by workspace. No I/O; `wasm32` build stays green.
- [ ] Native host adapter: sockets, clock, OS credential store, descriptor pin.
- [ ] `scry login`, `use`, `version`, `token issue/list/revoke`; exit status
  for success, failure with no effect and unknown outcome.

### Acceptance criteria
- A05, A06, A07 and A08 pass on Linux.

### Out of scope
- Remote routes (Phase 09).

### Risks / blockers
- Choice of async runtime, WebSocket and TLS crates; record each in
  `app/Cargo.toml` with its reason and check `cargo audit`.

## Phase 04 - Operations and shared state

Goal: mutations have durable outcomes and clients see one synchronized state.

### Tasks
- [ ] Operation journal: admission before side effects, deduplication,
  24-hour retention, `operation.get/cancel/acknowledge`, unknown outcomes.
- [ ] `state.subscribe/page/ready`, `event.state`, `event.resyncRequired`,
  snapshot and event-history limits.
- [ ] Client core: sync, durable pending-operation records through a storage
  trait, lookup before any retry.
- [ ] `scry op get/cancel/ack`, `scry daemon inspect`.

### Acceptance criteria
- A02, A11, A12 and A14 pass on Linux.

### Out of scope
- The services whose rows the sync carries.

## Phase 05 - Terminals

Goal: sessions run, attach and hand off control through 0.2.

### Tasks
- [ ] `terminal.create` by launch profile or argv with the captured login
  environment; resume, rename, clear, end, remove and exit retention.
- [ ] `screen-v1` checkpoints and updates from the terminal model; scrollback
  paging; colour and size query replies.
- [ ] Input streams, five-second leases, generations, `held` refusal,
  `terminal.takeControl`, resize by the holder.
- [ ] Stream scheduler with credit and slow-client shedding.
- [ ] Client core: terminal reconstruction and input control; uncertain input
  reported, never resent.
- [ ] `scry ls`, `new`, `attach` (with `Ctrl+]`), `resume`, `rename`, `end`,
  `remove`.

### Acceptance criteria
- A09, A15, A16, A17, A18, A19 and A20 pass on Linux.

### Notes
- Reuse the recordings in `crates/scryned/tests/recordings` for A19.

## Phase 06 - Attention and workspace services

Goal: projects, roots, profiles and attention live in the daemon.

### Tasks
- [ ] Roots, projects, session membership and metadata, with revisions.
- [ ] `profile.list` and `daemon.settings` from the settings file.
- [ ] Attention rows from `scryne-status`, plus OSC 9, OSC 777 `notify`,
  OSC 99 and OSC 9;4; `WatchRule` patterns; actions bound to revisions;
  `session.report`; `terminal.focus`.
- [ ] `scry inbox`, `read`, `dismiss`, `clear`, `report`, `project` and `root`
  commands.

### Acceptance criteria
- A01 and A22 pass on Linux; each notification sequence has a parser test.

## Phase 07 - Files and read scopes

Goal: files are read, watched and saved with conditional revisions.

### Tasks
- [ ] `file.locate/stat/list`, ranged conditional reads, watches.
- [ ] Uploads and `file.save` in replace and create mode, with retained
  recovery and admission limits.
- [ ] `scope.open/resolve/close` and scoped reads.
- [ ] Client core: the `light` whole-file save and its side-by-side conflict.
- [ ] `scry stat`, `ls-files`, `cat`, `get`, `put --rev`, `put --create`,
  `watch` and `edit` (`$VISUAL`/`$EDITOR`, keeps the copy on conflict).

### Acceptance criteria
- A23 (file service), A25, A26, A29, A30 and A35 (file service) pass on Linux.

## Phase 08 - Git and search

Goal: repository reads and search run as daemon services.

### Tasks
- [ ] Repository discovery and rows; `git.status/diff/log/worktrees`.
- [ ] Name search and text search jobs with output streams and cancellation.
- [ ] `scry git` and `scry search` commands.

### Acceptance criteria
- A46 passes for `scry` on Linux.

## Phase 09 - Routes

Goal: the same messages reach SSH, container and private WSS daemons.

### Tasks
- [ ] SSH route: verified host, remote descriptor, forwarding or byte bridge.
- [ ] Docker/Podman: one `exec` at login for the descriptor and token; then
  the published port, else the exec bridge. No SSH.
- [ ] Private WSS profiles with a trusted certificate or provisioned pin.

### Acceptance criteria
- A03 and A10 pass on Linux for local, SSH, container and private WSS.

## Phase 10 - Availability and limits

Goal: the daemon stops safely and holds every limit.

### Tasks
- [ ] `daemon.stop` and `daemon.retire` bound to the inspected revision; drain.
- [ ] Enforce and advertise every limit key; admission errors, never
  truncation.

### Acceptance criteria
- A13 and A21 pass on Linux.

## Phase 11 - macOS and Windows

Goal: native macOS and Windows match Linux.

### Tasks
- [ ] macOS: PTY, process groups, protected storage; run all passing rows.
- [ ] Windows: ConPTY, job objects, protected DACL storage, process lifetime;
  run all passing rows.

### Acceptance criteria
- Every row from Phases 03–10 passes on macOS and native Windows.

### Risks / blockers
- Needs a native Windows machine; WSL does not count. Developer runs macOS and
  Windows checks.

## Phase 12 - Conformance and close-out

Goal: an independent client agrees with `scry`, and 013 is evidenced.

### Tasks
- [ ] TypeScript light client on Node from the protocol reference only.
- [ ] Compare its A04 observations with `scry`.
- [ ] Mark each covered gap in the 012 gap register with evidence.
- [ ] Remove "Removed behavior" and other GPUI comparisons from `docs/` and
  the design page.

### Acceptance criteria
- A04 passes; R5 holds on all three platforms.
