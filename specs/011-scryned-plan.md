# Plan 011-scryned

Spec: [011-scryned-spec.md](011-scryned-spec.md). Clarification:
[questions 01](011-scryned-questions-01.md), [02](011-scryned-questions-02.md),
[03](011-scryned-questions-03.md).

## Gaps
- `setup` (R4.2) comes from `status_setup` (`app/src/sessions/terminal.rs:630`); the UI's colour, clipboard and pixel-size replies (R5.9) are at `terminal.rs:604`.
- The development script is `app/scripts/scryne-dev.sh`, not `scripts/scryne-dev.sh` (R6.1); it sets its own runtime directory from Phase 05.

## Phase 01 - Workspace and checkpoint fidelity

Goal: the emulator is chosen by the R10 restore-fidelity check, and its checkpoint serializer exists and passes (R5.4, R5.8).

### Tasks
- [x] Make `app/Cargo.toml` a Cargo workspace root, with new crates under `app/crates/`; the `scryne` package and its binaries are unchanged.
- [x] Add the `scryned` crate (library plus binary), empty apart from a `term` module.
- [x] Recordings under `app/crates/scryned/tests/recordings/`: Claude Code, Codex, vim, less and a shell with more than a screen of scrollback, each as raw PTY output plus the size, made with a script in `app/scripts/`.
- [x] Failing test first: replay each recording into an `alacritty_terminal` `Term`, split it at several offsets, serialize a checkpoint at the split, replay checkpoint plus remainder into a fresh `Term`, and compare grid, cursor, modes, scrollback, title and cwd with the uninterrupted replay.
- [x] The `alacritty_terminal` checkpoint serializer.
- [x] Only if it fails a recording that cannot be fixed: the same test with `libghostty-vt`, and the Zig build it needs. Not needed.
- [x] A test that bytes the emulator does not model (a kitty graphics sequence) pass through the output path unchanged.

### Acceptance criteria
- The fidelity test passes for every recording at every split.
- `cargo build`, `cargo test --workspace` and `cargo clippy --workspace --all-targets` pass with no new warnings.

### Out of scope
- PTYs, sockets, protocol.

### Risks / blockers
- `alacritty_terminal` exposes no serializer; keyboard and mouse mode flags and the alternate screen's saved cursor must be reconstructed from `TermMode` and the grids.
- If neither emulator passes, stop here: the plan is revisited.

### Notes
- Questions 01 Q6 prefers `alacritty_terminal` when both pass, so `libghostty-vt` is tried only on a failure.
- Gaps the checkpoint does not restore, none reached by a recording: the character `CSI b` repeats when a split falls between it and that character; a saved title of none above a saved title (comes back empty); the kitty keyboard stack (the emulator runs with `kitty_keyboard` off, as the UI does).
- Phase 03 must flush synchronized updates on `Processor`'s timeout, and feed cwd from OSC 3008 once `osc.rs` moves; the emulator tracks OSC 7 only.

### Evidence
- `app/crates/scryned/src/term/`: `mirror.rs` passes every `Handler` call to `Term` and records the state it hides (region, tab stops, active charset, titles); `scan.rs` follows vte's states, so a mid-sequence checkpoint stands for the last offset between sequences.
- `app/scripts/record-terminals.sh` records `shell`, `vim`, `less`, `claude`, `codex` at 100x30; agents send no prompt; UUIDs are blanked.
- `tests/fidelity.rs`: each recording at 92 splits, compared at the split and at the end; a synthetic stream of rarer state at every byte; a kitty graphics APC. Removing any part of the serializer fails it.
- `cargo build` ok; `cargo test --workspace --features trial`: 387 app, 6 `scryned`, all pass; `cargo clippy --workspace --all-targets --features trial`: the 12 baseline warnings, none in `scryned`.

## Phase 02 - Protocol and client core

Goal: `scryne-protocol` and `scryne-client` encode, decode, negotiate and track state with no I/O, and build for wasm (R1.1, R1.4, R2, R3.1–R3.3, R4).

### Tasks
- [x] Failing tests first for each rule below.
- [x] `scryne-protocol`: preamble, frame encode and decode with the 1 MiB limit, the type rules (R2.2), every 0.1 message as serde types with unknown fields ignored, compatibility levels and the agreed minor (R3.2), and the socket-name level (`p0.1`).
- [x] A status snapshot type for `session.changed` carrying what the Inbox and tooltips show (state, source, `msg`, app, agent, unread, age).
- [x] `scryne-client`: connections keyed by workspace ID; feed bytes and the time in, get bytes and events out; handshake and `refuse`; request ids and replies; `unsupported` handling; attach streams and dropping output below the held offset; controller and viewer; the reconnect schedule (1, 2, 5, 10, then 30 s); `ping` after 15 s idle.
- [x] A build check for both crates on `wasm32-unknown-unknown`, run by `cargo test` or a script the checks call.

### Acceptance criteria
- Unit tests cover every R2 rule, every R3.2 table cell (0.x minor + 1, major + 1, 1.x minor + 1, patch difference), R3.3, and the client's offsets, controller hand-off and reconnect times.
- Both crates build for `wasm32-unknown-unknown`.

### Out of scope
- Sockets, processes, the daemon.

### Risks / blockers
- `uuid` v4 needs `getrandom`'s wasm backend; keep ID generation out of the core and take IDs as inputs.

### Notes
- Not in R4.2, added to 0.1 so a client can tell a checkpoint from output: event `session.checkpoint {session_id, stream, offset, length}`, after which the stream's next `length` bytes are the checkpoint, raw; output frames follow with their offsets. Phase 03 must drop a stream's queued output before sending one.
- `controller` in `session.list` and `session.changed` is `{stream, client_id, client}`; phase 03 must make stream IDs unique across connections so `stream` names one attach.
- A known request whose fields do not parse is answered `error {code: "invalid"}`; a frame of a type ≥ 128 is skipped; a client demoted from controller reattaches as a viewer.

### Evidence
- `app/crates/scryne-protocol/src/`: `envelope.rs`, `writer.rs`, `version.rs`, `message.rs`. `app/crates/scryne-client/src/lib.rs`: `Client`, which takes bytes and `Duration` times and returns frames and events.
- 28 protocol tests (every R2 rule, every R3.2 cell, unknown fields, `unsupported`); 27 in `scryne-client/tests/client.rs` (handshake, refuse and retire, duplicate route, offsets, checkpoints, controller hand-off, reconnect times, ping); `tests/wasm.rs` builds both crates for wasm32 and fails if `uuid` gains `v4`. Client tests were red before the client existed; protocol tests were written beside their code, so mutations of `negotiate`, the type rule, the drop rule, the schedule and demotion were checked to fail them.
- `cargo build` ok; `cargo test --workspace --features trial`: 387 app, 6 `scryned`, 28 protocol, 28 client, all pass; clippy: the 12 baseline warnings, none new. The wasm test needs `rustup target add wasm32-unknown-unknown` once per machine.

## Phase 03 - The daemon's sessions

Goal: `scryned` serves sessions over the local socket, with attach, checkpoint, controller and back-pressure (R5, R6.1, R6.3–R6.5).

### Tasks
- [x] Move `osc.rs` and `status.rs` from `app/src/sessions/` into a GPUI-free crate both sides use; move `LineWatcher` and `WatchRule` with them.
- [x] `scryne-transport`: runtime-directory resolution (R6.1) and the local socket client.
- [x] Daemon: socket with 0700/0600 modes and the peer-UID check; workspace ID in the state directory; logs to stderr or the log file.
- [x] Sessions: PTY and process group, the phase 01 emulator with 10,000 rows, OSC, watch and status; PTY reading on its own thread, never waiting on a client.
- [x] Every 0.1 request and event; `session.end` hangs up then kills after 3 s; `session.clear` sends fresh checkpoints; query replies (R5.9).
- [x] Attach takes checkpoint and offset in one step; output frames carry the offset; newest `control` attach is controller.
- [x] Writer: control first, then 64 KiB chunks in turn per stream; 4 MiB queue per connection, then drop and a fresh checkpoint.
- [x] Integration tests driving a daemon in a temporary runtime directory through `scryne-client`.

### Acceptance criteria
- Tests cover create, list, attach with checkpoint, reattach with no gap or duplicate, controller hand-off, viewer input refused, resize by controller only, end, exit, status events, `unsupported` keeping the connection, peer-UID refusal.
- Slow client (R10): one client stops reading for 60 s under continuous output; daemon memory stays bounded and another session's echo stays under 20 ms.

### Out of scope
- Start, stop, idle exit, command transports, `scry`.

### Risks / blockers
- The status model times with `Instant`; ages sent on the wire must be durations.

### Notes
- `scryned serve` runs the daemon in the foreground; phase 04's `start` runs it detached.
- An exited session is removed (`session.removed`) right after its exit's `session.changed`.
- Added to 0.1: `session.checkpoint` carries `size`, and viewers get a fresh one on resize. The status snapshot carries the report's `title`.
- Phase 04 adds retire after `refuse` and exit after the last session; a refusal now just closes.
- Phase 05 deletes the app's `clear_term` (`Emulator::clear` replaces it).

### Evidence
- `crates/scryne-status/`: `osc`, `status` and a channel-free `watch`, re-exported by the app. `crates/scryne-transport/`: `paths` and `local::Link`.
- `crates/scryned/src/`: `daemon.rs`, `conn.rs` (writer thread, 4 MiB rule, refresh once drained), `session.rs` (read, write, wait threads), `pty.rs`. Also new: `Writer::queued_output`, `drop_stream` and `drop_data`. Phase 01's two notes are done.
- `tests/daemon.rs`, 16 tests, covers every criterion. `tests/slow_client.rs` runs 5 s in the suite. The 60 s `--ignored` run: worst echo 1.25 ms, RSS 28,384 → 28,392 KiB.
- Tests were written with the code, not first; these mutations fail them: no output cap, input from any attach, resize by anyone, no checkpoint tail, an unclosed pre-`hello` error.
- `cargo build` ok. `cargo test --workspace --features trial`: 306 app, 82 status, 30 protocol, 28 client, 5 transport, 25 `scryned`, all pass. Clippy: the 12 baseline warnings, none in `crates/`.

## Phase 04 - Lifecycle, transports and `scry`

Goal: daemons start themselves, are reached locally or over a command, and are run from `scry` (R3.4, R3.5, R6.2, R7, R8).

### Tasks
- [x] Failing tests first: shorthand expansion, `--scryned`, the R3.5 refusal wording, the `daemon.stop` confirm flow.
- [x] `scryned start`: detached under `setsid` or, with linger, `systemd-run --user --scope`; the `KillUserProcesses` warning; a start lock so concurrent starts make one daemon; log file rotated at 10 MB.
- [x] Idle exit after 10 minutes with no sessions and no connections.
- [x] `refuse` with its session list; `daemon.retire`.
- [x] `scryned connect --stdio`, `stop`, `version`.
- [x] `scryne-transport` command transport; `scry ls`, `new`, `attach` (raw mode, `Ctrl+]` detaches), `stop`, `version`, `retire` with `--via`, `--ssh`, `--docker`, `--podman`, `--scryned`.
- [x] Static musl builds of `scryned` and `scry` for x86-64 and arm64, and a script that makes them.
- [ ] By hand (owner): R10's Remote and Logout rows.

### Acceptance criteria
- Tests: two starters give one daemon; version cases from R10 against test daemons built at other levels; retire then end the last session exits the old daemon.
- By hand: Remote and Logout rows of R10, on the other machine and the devbox.

### Out of scope
- Any UI change.

### Risks / blockers
- Logout and remote checks need the owner's machines; record them as manual evidence.

### Notes
- `scry` without a route starts the local daemon as the UI does (`ls`, `new`, `attach`); `stop`, `version` and `retire` never start one.
- `--via` takes every argument up to a `--` or the end, so it goes after the other options.
- A refused connection that sends anything but `daemon.retire` is closed; `daemon.retire` from a welcomed connection is `invalid`.
- Phase 05 uses `launch::ensure_running` (it runs `scryned start`, so the daemon is never the UI's child), `launch::logout_warning` and `refusal_message`.

### Evidence
- `crates/scryne-transport/src/`: `route.rs` (options and shorthands), `link.rs` (was `local.rs`: local socket or command, `poll`-driven), `launch.rs`, `stop.rs`. `crates/scryne-client`: `refusal_message`.
- `crates/scryned/src/`: `start.rs` (lock, `systemd-run` then `setsid`, `serve --detached`), `log.rs` (timestamps, rotation), `cli.rs`, `scry/` (the `scry` binary, in this package so its tests run both binaries); `daemon.rs` gains `Config::protocol` and `idle_exit`, the refused state, idle and retired exit. `scripts/static-build.sh` writes `target/static/{x86_64,aarch64}/`.
- Tests, written first and red: `scryne-client/tests/refusal.rs` (3), `scryne-transport/tests/route.rs` (6), `scryned/tests/lifecycle.rs` (12: every R10 version case, retire, idle exit, stop flow, four concurrent starters, `connect --stdio`), `scryned/tests/scry.rs` (4, `attach` driven through a PTY).
- `connect --stdio` copies with a read/write loop: `io::copy` splices pipe to socket and stalled the bridge.
- Static x86-64 binaries run start, `new`, `ls`, `--via`, `stop` by hand; arm64 is built (rust-lld) but not run. The `systemd-run` path is untested here (Linger=no).
- `cargo fmt --check` and `cargo clippy --workspace --all-targets --features trial -D warnings` clean; `cargo test --workspace --features trial`: 306 app, 82 status, 30 protocol, 31 client, 11 transport, 43 `scryned`, all pass; `cargo audit`: no advisories.

## Phase 05 - The UI on the daemon

Goal: every UI session runs on the local daemon, and survives the UI closing or the connection dropping (R1.3, R3.5, R7.3, R9).

### Tasks
- [x] `TerminalSession` keeps its `Term` as a client-side screen fed by checkpoint and output; input, resize, status actions, rename (`meta`), clear and end become requests. Its emulator's own replies are dropped except R5.9's three, sent while controller. Remove the app's PTY code.
- [x] Launch: connect or start the local daemon; reattach saved sessions it holds; restore the rest as today with the banner.
- [x] Status, unread and Inbox rows from `session.changed`; focus-read sends `mark-read`.
- [x] Disconnected tab state and reconnect schedule (R9.3).
- [x] Other-level sockets: `hello`, refusal message, **Retire old scryned**, **Stop scryned…** listing sessions; both versions in the tooltip.
- [x] `app/scripts/scryne-dev.sh` sets its own `SCRYNE_RUNTIME_DIR`; the trial runs its own daemon the same way.
- [x] The Linux install and macOS bundle scripts install `scryned` and `scry` beside `scryne`.
- [ ] By hand (owner): R10's `kill -9` row with Claude Code.

### Acceptance criteria
- Trial checks: reattach after a restart, Disconnected state, reconnect, Inbox from daemon status.
- By hand: R10's `kill -9` row with Claude Code.
- The full trial passes, the same in two runs; workspace tests and clippy pass.

### Out of scope
- Remote sessions in the UI (spec 012).

### Risks / blockers
- The UI keys sessions by `u64` (`terminal.rs:231`); keep it locally and map to the session UUID.
- Every trial check that spawns a terminal now depends on the daemon; failures there will be broad.

### Notes
- The quit prompt names only unsaved documents: sessions keep running on scryned.
- Typing in a session another UI controls takes control back.
- **Stop scryned…** on another level retires it, then hangs up each listed session's process group (`kill` after 3 s); there is no cross-level `session.end`. On Windows the signal is a no-op.
- Sessions get scryned's environment plus the spec's and `session_env`, not the UI's.
- A trial restart is a second in-process UI that reattaches, so sections end only their own sessions.
- `scryned` is a dev-dependency and an optional `trial` dependency; `regex` and `polling` are gone.
- The UI starts the `scryned` beside its own executable, else the one on `PATH`.

### Evidence
- New in `app/src/`: `sessions/daemon.rs` (connection, screens, reconnect, refusals), `sessions/status_view.rs`, `workspace/daemon.rs` (tooltip, dialogs), `bin/trial/scryned.rs`. Rewritten: `sessions/terminal.rs`, `workspace/quit.rs`.
- Tests written with the code, not first: `daemon.rs` 3 (early input, reattach without resending, a failed start), `status_view.rs` 5, `terminal.rs` 2, `scryne-client` 2.
- Trial: `scryned.connected`, `.disconnected`, `.reconnect`, `.refusal`, `.stop-other`, `inbox.daemon-status`, `restore.restart-reattach`, `restore.restart-screen`, `sessions.quit-keeps-sessions`. Full trial: 212/215, identical runs; the 3 failures are the expected ones.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets --features trial -D warnings` (also with `previews`) clean; `cargo test --workspace --features trial`: 308 app, 82 status, 30 protocol, 33 client, 11 transport, 43 `scryned`, all pass; `cargo audit`: no advisories.

## Phase 06 - Final-review fixes: protocol, daemon and `scry`

Goal: close the protocol, daemon and `scry` items of the [final review](011-scryned-final-review.md); each fix has a regression test written first.

### Tasks
- [x] I1 (daemon side): `daemon.stop` joins the messages every version keeps and is accepted after `refuse` (amend R3.1).
- [x] I2: refuse oversized `meta` at `session.create` and `session.meta`; a reply too large for a frame is an `error`, never a panic.
- [x] I3: `session.end` kills the group after 3 s even once the leader has exited.
- [x] I4: check on Ubuntu whether logout with linger off removes `$XDG_RUNTIME_DIR`; if it does, the default runtime directory becomes `<state dir>/run` (amend R6.1).
- [x] I9: queued `session.changed` coalesces per session, and control bytes count toward the 4 MiB cap.
- [x] I10: an output offset that overflows is a protocol error.
- [x] I11: `session.removed` follows the session's queued output.
- [x] I12: `scry attach` forwards only R5.9's three replies and resets the terminal's modes on exit.
- [x] I8 (client): a reconnect reattaches as `view` unless this client is still the controller.
- [x] C1: a refused connection is never retried. C2: a message before `welcome` ends the handshake. C3: stale workspace IDs and duplicate connections are removed.
- [x] C7: `create` spawns outside the session-map lock. C8: a create racing `daemon.stop` is ended; stop ends only the sessions it listed.
- [x] C9: no integer `as` casts in `crates/`. C10: the duplicated writer and frame code is merged.

### Acceptance criteria
- A test fails before and passes after each item; workspace fmt, clippy, tests and audit pass.

### Out of scope
- UI changes (Phase 07); debt items T1–T9.

### Risks / blockers
- R10's Logout row is still the owner's check.

### Notes
- I4: `/run/user/1000` is a tmpfs that `user-runtime-dir@.service` mounts; pam_systemd(8): "removed on the user's final logout".
- The UI and `scry` no longer see a daemon started before this phase; stop it once with `SCRYNE_RUNTIME_DIR=$XDG_RUNTIME_DIR/scryne scryned stop`.
- I8: a client that held control lists sessions before reattaching, and takes control only if no other client holds it.
- Added to 0.1: `daemon.stop {sessions}`, errors `changed` and `too-large`, `meta` ≤ 4 KiB. Spec amended: R3.1, R3.2, R4.1–R4.3, R5.5, R5.7, R6.1.
- Phase 07: **Stop scryned…** sends `daemon.stop {confirm, sessions}` on a refused connection; `stop_other` and `platform::signal_group` go.
- A stopping daemon now replies before it exits, and gives connections 2 s to drain.

### Evidence
- Red first: writer 4, message 2, client 9, daemon 4, lifecycle 3, `conn.rs` 4, `daemon.rs` 2, `paths.rs` 1, `scry.rs` attach. With their code: `replies.rs` 3. C9, C10 and the drain rest on existing tests; enum casts in `checkpoint.rs` stay.
- fmt and clippy `-D warnings` clean; tests: 308 app, 82 status, 36 protocol, 42 client, 11 transport, 61 `scryned`, all pass (the `scryned` suite 8 runs in a row). 60 s slow client: worst echo 1.6 ms, RSS flat at 29.8 MB. `cargo audit`: no advisories.
- Full trial: 212/215 in both runs, identical; the 3 failures are the expected ones. Every `scryned.*` and `restore.restart-*` check passes.

## Phase 07 - Final-review fixes: the UI

Goal: close the UI items of the final review.

### Tasks
- [x] I1 (UI): **Stop scryned…** on another level re-handshakes and stops through `daemon.stop`; no process signals.
- [x] I5: a screen counts as rebuilt only once the whole checkpoint has been fed to it.
- [x] I6: closing a tab forgets its attachment in any connection state; an `end` that could not be sent is reported.
- [x] I7: a lost connection clears every screen's held input.
- [x] I14: the UI shows the logout warning.
- [x] I15: **Stop scryned…** for the UI's own daemon from the status bar's `scryned` item; reword R7.4.
- [x] C4: retire and stop run off the UI thread. C5: one refusal dialog per launch, none after Retire. C6: `session.removed` drops the client's attachment.
- [x] Update the final review's markers and add its Resolution section.

### Acceptance criteria
- A test fails before and passes after each item; the full trial passes the same in two runs.

### Out of scope
- Windows (I13, deferred to `TODO.md`); macOS checks (a follow-up per the project's rule).

### Risks / blockers
- I5 and I6 are races; their tests must drive a checkpoint and a loss through one read.
- The full trial takes over 15 minutes for its two runs; give it a longer timeout. A trial killed mid-run leaves its `trial-output/run-N` daemon and sessions running: stop it with `SCRYNE_RUNTIME_DIR=trial-output/run-N SCRYNE_STATE_DIR=trial-output/state-N scryned stop --yes`.

### Notes
- Stop scryned… is on the status bar item's right-click menu; for any level it lists the daemon's sessions afresh, then sends `daemon.stop {confirm, sessions}`.
- `Event::Checkpoint` carries `length`; the screen counts the bytes fed. `Client::forget` drops an attachment in any state; `session.removed` drops it too.
- `TerminalSession::shutdown` and `Sessions::close` return an error when `session.end` cannot be sent; End session and project removal show it.
- A retired daemon still refuses at the next launch until its last session ends.
- `platform::Signal` and `signal_group` are gone.

### Evidence
- Red first: client 4 (`forgetting_*`, `a_session_forgotten_*` ×2, `a_removed_session_*`); `sessions/daemon.rs` 7 against a scripted daemon that sends the checkpoint or the loss in one read (I5 ×2, I6, I7, C6, stop own and other level). I5, I6, I7 and C6 failed at run time for the expected reason; the two client fixes were reverted one at a time and each failed one test.
- Trial, new: `scryned.end-while-disconnected`, `.logout-warning`, `.stop-own-prompt`, `.retire`; reworked `.stop-other`. Full trial 216/219 in both runs, identical; the 3 failures are the expected ones.
- fmt and clippy `-D warnings` clean; tests: 315 app, 82 status, 36 protocol, 46 client, 11 transport, 61 `scryned`, all pass; `cargo audit`: no advisories (one yanked-crate warning, `async-executor`).
- Not tested here: `logout_warning`'s logind detection (this host has `KillUserProcesses=no`); the trial shows the warning directly.


## Phase 08 - Second final-review fixes

Goal: close I16–I21 and C11–C22 of the [final review](011-scryned-final-review.md); each fix has a regression test written first where a test can show it.

### Tasks
- [x] I16: a reconnect reattaches only the attachments held at the loss.
- [x] I17: while a screen holds input, later input joins the held bytes.
- [x] I18: a `session.end` lost with the connection is sent again once it is back.
- [x] I19: a refusal quotes the client's name and version briefly; an unsendable refusal closes the connection.
- [x] I20: an exiting daemon kills every group hung up in its last 3 s that has a member left.
- [x] I21: a session size above 2,000 columns or 1,000 rows is `invalid`; the UI clamps to it (amend R4.2).
- [x] C11: no `#![allow(dead_code)]` in `scryned`'s test support.
- [x] C12: `Client::is_rebuilding` and `Client::agreed` go.
- [x] C13: a test keeps the envelope's two copies of each limit equal.
- [x] C14: `MAX_META`'s comment says what it bounds.
- [x] C15: `Launch.retired` goes; the trial checks that a launch probes once.
- [x] C16: the UI uses the client's `disconnected` code.
- [x] C17: `Notice::ControlLost` goes.
- [x] C18: one handshake for the UI's one-off daemon calls.
- [x] C19: the C7 test goes through `create`.
- [x] C20: a create whose reply is too large ends its session.
- [x] C21: `scry attach` forwards `CSI 1;m R` only for `m` 2–16.
- [x] C22: the README's trial count.
- [x] Phase review artifact; the final review's markers and Resolution.

### Acceptance criteria
- A test fails before and passes after each item that a test can show; workspace fmt, clippy, tests and audit pass; the full trial passes the same in two runs.

### Out of scope
- T10, T11 and the other debt items; splitting `sessions/daemon.rs` (T7).

### Risks / blockers
- I16 and I17 are races; their tests must place the attach or the keys inside the window in one scripted read.
- R10's owner checks remain open after this phase.

### Notes
- I18: an end lost with the connection is sent again on reconnect, so the session ends even if its tab has closed.
- I21: the UI clamps its wanted size to `Size::MAX`; the spec bounds it in R4.2's table.
- C11: `crates/scryned-test-support` is a dev-dependency of `scryned` only.

### Evidence
- [Phase 08 review](011-scryned-phase-08-review.md): one row per item with its fix and test.
- Red first: client 1 (I16), UI 2 (I17, I18), daemon 3 (I19, I21, C20), lifecycle 1 (I20, a real `scryned`), `scry` replies (C21). Mutation-checked: C13, C19.
- fmt and clippy `-D warnings` clean; tests: 317 app, 82 status, 38 protocol, 47 client, 11 transport, 63 `scryned`, all pass; `cargo audit` exits 0. Full trial: 216/219 in both runs, identical outcomes; the 3 failures are the declared ones; every `scryned.*` check passes, including the reworked `scryned.retire`.

## Phase 09 - Third final-review fixes

Goal: close I22, I23 and C23–C28 of the [final review](011-scryned-final-review.md); each fix has a regression test written first where a test can show it.

### Tasks
- [x] I22: an exit kills only groups hung up less than 3 s ago.
- [x] I23: a welcomed client's name and version are kept briefly.
- [x] C23: a create whose reply would not fit is refused before it registers.
- [x] C24: `scry new` and `scry attach` clamp the terminal's size to `Size::MAX`.
- [x] C25: a forgotten session leaves the reconnect's reattach list.
- [x] C26: trial `scryned.retire` drops `offered_again`; `Launch`'s comment names the mechanism.
- [x] C27: the C20 test states its `ARG_MAX` need; the lifecycle SAFETY comment is accurate.
- [x] C28: `TODO.md`'s current-cycle line and spec 011 debt entry.
- [x] Phase review artifact; the final review's markers and Resolution.

### Acceptance criteria
- A test fails before and passes after each item a test can show; workspace fmt, clippy, tests and audit pass; the full trial passes the same in two runs.

### Out of scope
- T1–T15, and the owner checks (T9).

### Risks / blockers
- I22's test needs a live process group the test owns, entered with an old timestamp.

### Notes
- C23 moves C20's check: `create_with` takes a check of the session's description before `register`.

### Evidence
- [Phase 09 review](011-scryned-phase-09-review.md): one row per item with its fix and test.
- Red first: I22, I23 (`session.list` `too-large`), C24, C25 (two attaches); C23's test is new API.
- fmt and clippy `-D warnings` clean; workspace tests all pass; `cargo audit` exits 0. Full trial: 216/219 in both runs, identical outcomes; the 3 failures are the declared ones.
- R10's owner checks remain open.
