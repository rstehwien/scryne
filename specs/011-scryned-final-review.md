# Final Review - 011 scryned

## Executive summary
- Phases 01 to 04 are committed (`0cb2058`..`c41e245`); Phase 05, the UI on the daemon, is in the working tree, uncommitted (24 files, +820 −916). The new crates hold about 11,700 lines: `scryne-protocol`, `scryne-client`, `scryne-transport`, `scryne-status` and `scryned` with `scry`.
- Method: my own reading of the spec, the plan and the code, plus three parallel read-only reviewers (protocol and client; daemon and transport; the Phase 05 UI). I re-read the code behind every finding kept here. CONFIRMED means I traced the failure in the code; PLAUSIBLE means the mechanism is real but depends on behaviour outside the code (logind, timing). The same model family wrote the code, so the review is not independent.
- Verified now on Linux: `cargo fmt --check` clean; `cargo clippy --workspace --all-targets --features trial -- -D warnings` clean; `cargo test --workspace --features trial` all pass (308 app, 82 status, 30 protocol, 33 client, 11 transport, 43 `scryned`; the 60 s slow-client run is `--ignored` and was not rerun); `cargo audit` no advisories (one yanked-crate warning, `async-executor` 1.14.0). Full trial run 1: 212/215, only the 3 declared failures (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`). Run 2 was cut off at `sessions.resume` by my 15-minute timeout, not by a failure, with no new failure up to that point; so "the same in two runs" is not re-verified here.
- No critical findings. Fifteen important ones. The design is sound and well layered; the defects are at the edges: connection loss in the UI, a few daemon limits, `scry attach`, and four places where the code does less than the spec says (logout warning, Stop scryned for the UI's own daemon, `session.end`'s kill, the queue cap).
- Owner checks not run: R10's `kill -9`, Remote and Logout rows (plan Phases 04 and 05). I4 below predicts the Logout row may fail. Acceptance is therefore not met.

## Spec compliance
| Requirement | Verdict | Evidence / finding |
|---|---|---|
| R1.1 | met | crate graph; GPUI-free crates under `app/crates/` |
| R1.2 | met on Linux x86-64 | `scripts/static-build.sh`; arm64 built, not run; macOS bundle not built (T8) |
| R1.3 | met, one exception | Stop on another level signals process groups, not a request (plan Phase 05 Notes); I1 |
| R1.4 | met | `scryne-client/tests/wasm.rs` |
| R2.1, R2.2 | met | `envelope.rs`, 28 protocol tests |
| R3.1–R3.3 | met | `version.rs`, `client.rs` tests; C2 |
| R3.4, R3.5 | met | `lifecycle.rs`, `refusal.rs`; trial `scryned.refusal` |
| R4 | met, with additions | `session.checkpoint`, `invalid` (plan Phase 02, 03 Notes) |
| R5.1–R5.4 | met in the daemon | `daemon.rs` tests; the UI side has I5 |
| R5.5 | met in the daemon | the client retakes control on reconnect, I8 |
| R5.6 | met for resending | input held before a checkpoint survives a loss, I7 |
| R5.7 | partly | output is capped; control frames are not, I9 |
| R5.8 | met | `fidelity.rs` kitty APC |
| R5.9 | met in the UI | not in `scry attach`, I12 |
| R6.1 | met | `paths.rs`; runtime directory at logout, I4 |
| R6.2–R6.5 | met | `route.rs`, `link.rs`, `writer.rs`; C3 |
| R7.1 | partly | `scryned start` warns; the UI does not, I14. `systemd-run` path untested |
| R7.2 | met | `lifecycle.rs` idle exit |
| R7.3 | partly | the UI's Stop scryned… exists only for other levels, I15 |
| R7.4 | wording | an open UI starts a fresh daemon after a stop, as R7.1 says; R7.4 to be reworded, I15 |
| R8 | met | `scry.rs`, `route.rs`; I11, I12 |
| R9.1–R9.5 | met on Linux | trial `scryned.*`, `restore.restart-*`, `inbox.daemon-status`; Windows build broken, deferred, I13 |
| R10 restore fidelity, versions, unknown request, two starters | met | `fidelity.rs`, `lifecycle.rs`, `daemon.rs` |
| R10 slow client | met as tested | the test's session never changes status; I9 |
| R10 `kill -9`, Remote, Logout | not run | owner checks; I4 |

## Architecture assessment
- The layering is the strongest part. `scryne-client` is a sans-I/O state machine (bytes and a `Duration` in, frames and events out), so 33 client tests run without sockets or clocks, and the wasm build keeps it honest. `scryne-protocol` holds only encoding and version rules; `scryne-status` is shared by the daemon and the UI rather than copied.
- The daemon runs read, write and wait threads per session and a writer thread per connection. The lock order (session state → connections → a connection's queue) is consistent, and the PTY reader never waits on a client: it only queues, under a cap.
- The checkpoint serializer is verified harder than anything else in the cycle: 92 splits per recording, a synthetic stream at every byte, and mutations that fail it.
- `app/src/sessions/daemon.rs` (918 lines) mixes the transport and its threads, screen parsing, the launch handshake, other-level probing, retire and stop. The connection-loss defects (I5–I7) live in the seams between the driver thread, `Screen` and the client's attachment state: three places that each hold part of "is this session attached". T7.
- Test discipline is recorded honestly: Phases 03 and 05 wrote tests with the code rather than first, and checked key ones by mutation. The gaps below are mostly paths no test drives: loss mid-attach, oversized messages, ordering of exit against output.

## Critical issues
- None.

## Important improvements
- [-] I1. Daemon side fixed in plan Phase 06 (`a_refused_connection_can_list_and_stop_the_daemon`); the UI side is owned by plan Phase 07. CONFIRMED. **Stop scryned…** on another level can signal unrelated process groups. `stop_other` (`app/src/sessions/daemon.rs:491`) sends SIGHUP, then SIGKILL 3 s later, to the PIDs in the `refuse` taken when the UI launched (`workspace/daemon.rs:99`). The dialog can be confirmed hours later; any listed session that ended since has a PID that may now lead another of the user's process groups. Fix: re-handshake at confirm time and signal only the sessions that `refuse` still lists, and skip the delayed kill for a group whose leader is gone.
- [x] I2. Fixed in plan Phase 06: `meta_over_4_kib_is_refused`, `a_reply_too_large_for_a_frame_is_an_error_…`. CONFIRMED. A control frame over 1 MiB panics a daemon thread. `Conn::send` and `Conn::checkpoint` call `frame().expect("control messages fit in a frame")` (`crates/scryned/src/conn.rs:65`, `:123`). `meta` is client data; two sessions with 600 KB of `meta` make `session.list`, and `refuse`, too large. The connection's thread unwinds past `serve_stream` (`daemon.rs:178`), so `open` is never decremented and the daemon never idles out. Fix: refuse oversized `meta` at `session.create`/`session.meta`, and answer an oversized reply with `error` instead of panicking.
- [x] I3. Fixed in plan Phase 06: `end_kills_a_group_member_that_outlives_the_leader`. CONFIRMED. `session.end` does not kill group members that outlive the leader. `end` (`crates/scryned/src/session.rs:424`) skips SIGKILL once the session is removed, so a child that survives the hang-up after its leader exits keeps running; R4.2 says hang up, then kill after 3 s. Fix: signal the group regardless; ESRCH is harmless. Test with a `nohup` child.
- [x] I4. Fixed in plan Phase 06: default runtime directory is `<state dir>/run` (R6.1); R10 Logout row still the owner's. PLAUSIBLE. The socket can vanish at logout. Without linger, logind removes `$XDG_RUNTIME_DIR` at the user's last logout, taking `scryned-p0.1.sock` with it (`crates/scryne-transport/src/paths.rs:49`). The daemon keeps running but unreachable; the next connection starts a second daemon with the same workspace ID, and the old one's `stop` wake (`daemon.rs:268`) connects to nothing, so it never exits. This is exactly R10's Logout row. Fix options: put the socket under `<state dir>/run` when linger is off, or have the daemon recreate its socket; confirm with the owner check.
- [ ] I5. CONFIRMED (race). The UI can resize a screen while a checkpoint is still being written into it. `step` decodes a whole 64 KiB read before handling its events, so for a small checkpoint the client has finished it (`is_rebuilding` false) when `Event::Checkpoint` is handled; `attached_once_rebuilt` (`app/src/sessions/daemon.rs:714`) takes `rebuilding` and sends `Notice::Attached` before any checkpoint byte is fed. `apply_size` (`sessions/terminal.rs:518`) may then resize the `Term` and send `session.resize` mid-checkpoint. Fix: mark the screen rebuilt from the bytes fed to it, not from the client's decode position.
- [ ] I6. CONFIRMED. A tab closed while disconnected, or before its attach reply, leaves the session running and silently reattached. `shutdown`'s `session.end` fails with `NotConnected` (`sessions/terminal.rs:576`), and `forget` (`sessions/daemon.rs:430`) detaches only when the client knows the stream, which `lose` cleared. The client keeps the attachment and reattaches it as controller on reconnect, with no screen. Fix: a client call that forgets an attachment in any state; queue the end for the reconnect or show that it did not happen.
- [ ] I7. CONFIRMED. Input typed before the first checkpoint survives a lost connection. The `Disconnected` handler clears `core.pending` but not each `Screen::pending` (`sessions/daemon.rs:89`, `:672`), so keys typed while Attaching, or held by `take_control`, are sent after a reconnect minutes later; the field's own comment says this never happens. Fix: clear every screen's `pending` on loss.
- [x] I8. Fixed in plan Phase 06: `a_reconnect_takes_control_back_only_when_no_other_client_holds_it`. CONFIRMED. A reconnect takes control back from a newer controller. The client sets `mode = View` only when it sees the demotion (`crates/scryne-client/src/lib.rs:613`); if `scry attach` takes the session while the UI is disconnected, the UI reattaches with `Control` (`lib.rs:568`) and demotes it. The comment at `lib.rs:614` states the opposite intent. Fix: reattach as `view` and take control only on input (as Phase 05's take-control already does), or record the choice in the spec.
- [x] I9. Fixed in plan Phase 06: `conn.rs` tests; R5.7 amended. CONFIRMED. The per-connection cap counts only output. `Conn::send` (`conn.rs:64`) queues every `session.changed` and `session.created` without limit, so a stalled client under title or status churn (an agent's spinner) grows daemon memory without bound; R5.7 and R10's slow-client row. Fix: coalesce `session.changed` per session while queued, or count control bytes toward the cap and treat overflow as a slow client.
- [x] I10. Fixed in plan Phase 06: `an_output_offset_that_overflows_is_a_protocol_error`. CONFIRMED. A client trusts the peer's output offset. `let end = offset + bytes.len() as u64;` (`lib.rs:638`) panics in debug and wraps in release for an offset near `u64::MAX`, corrupting `held`. Over `ssh` the peer is not this process. Fix: `checked_add`, and a protocol error on overflow.
- [x] I11. Fixed in plan Phase 06: `session_removed_follows_the_sessions_queued_output`. CONFIRMED. `session.removed` overtakes a session's last output. It is a control frame (`daemon.rs:282`), and the writer sends control before queued data; `scry attach` returns on it (`crates/scryned/src/scry/attach.rs:128`), losing up to the whole queue. Fix: send the removal as the stream's last item, or have `scry attach` drain its stream before returning.
- [x] I12. Fixed in plan Phase 06: `scry/replies.rs`, `attach_types_into_the_session_…`. CONFIRMED. `scry attach` forwards the real terminal's answers as input (`attach.rs:136`). The program's queries pass through to the real terminal, which answers on stdin; the daemon's emulator has already answered, so the program gets two replies (R5.9). On exit only termios is restored, not the modes the checkpoint replayed (alternate screen, mouse, keyboard). Fix: filter replies other than R5.9's three, and write a mode reset on exit.
- [-] I13. Deferred: Windows is not a target for this cycle; the UI targets macOS and Ubuntu. Owner: the Windows entries under "Toward daily use of scryned" in `TODO.md` (Windows UI on a WSL daemon over a `wsl:` command transport; a native Windows daemon later). CONFIRMED by reading: the UI no longer builds for Windows: `sessions/daemon.rs` uses `std::os::unix::net::UnixStream` and `libc::poll` unconditionally, `libc` is a `cfg(unix)` dependency, and `scryne-transport` is Unix-only.
- [ ] I14. CONFIRMED. The UI does not warn about logout (R7.1). `ensure_running` sends `scryned start`'s warning to the UI's stderr (`crates/scryne-transport/src/launch.rs:42`); nothing calls `logout_warning` in `app/src/`. Fix: call it after launch and show a notification.
- [ ] I15. CONFIRMED. Two gaps against R7. (a) Every `ReconnectDue` runs `open` → `scryned start` (`sessions/daemon.rs:687`), so after `scryned stop --yes` an open UI starts a fresh, empty daemon within a second. That is R7.1's behaviour and is kept; R7.4's "nothing … restarts a daemon unasked" is reworded to mean a running daemon is never stopped or replaced unasked. (b) There is no **Stop scryned…** for the UI's own daemon (R7.3 names one; the plan scoped it to other levels): add it to the status bar's `scryned` item, with R7.3's session list.

## Cleanup opportunities
- [x] C1. Fixed in plan Phase 06: `a_refused_connection_that_breaks_the_protocol_is_never_retried`. A refused connection is retried after any protocol error: in `Refused`, a `protocol-error` or a bad frame goes through `lose` (`lib.rs:489`, `:665`), which schedules a reconnect. Only a misbehaving daemon triggers it.
- [x] C2. Fixed in plan Phase 06: `any_message_before_welcome_ends_the_handshake`. An unknown message with an `id` before `welcome` gets `unsupported` (`lib.rs:478`) instead of ending the handshake (R3.1).
- [x] C3. Fixed in plan Phase 06: `a_reconnect_to_another_workspace_…`, `a_duplicate_connection_is_removed`. `workspaces.insert` on reconnect (`lib.rs:564`) never drops this connection's earlier workspace ID, and connections closed as duplicates are never removed (`lib.rs:557`).
- [ ] C4. `retire_refused` and `stop_refused` do blocking socket I/O on the UI thread, up to about 4 s (`workspace/daemon.rs:91`).
- [ ] C5. The refusal dialog appears in every new window, and again after Retire: `probe_refusals` runs per `Workspace` (`workspace/mod.rs:646`), and a retired daemon still refuses.
- [ ] C6. The UI ignores `session.removed` (`sessions/daemon.rs:646`); the client's attachment stays until the next reconnect, whose reattach fails.
- [x] C7. Fixed in plan Phase 06: `a_create_holds_no_lock_while_its_process_starts`. `create` holds the daemon's session map across fork and exec (`daemon.rs:558`), so every connection's keystroke lookup waits on a slow spawn.
- [x] C8. Fixed in plan Phase 06: `a_create_that_finishes_after_a_stop_is_ended`, `a_confirmed_stop_ends_only_the_sessions_it_listed`. PLAUSIBLE. `create` checks `stopping` before taking the session map, so a create racing `daemon.stop` can leave an orphaned session; `stop`'s confirm can also end sessions created after its listing.
- [x] C9. Fixed in plan Phase 06: integer casts replaced; enum discriminant casts stay. Integer `as` casts against AGENTS.md: `lib.rs:31`, `:627`, `:630`, `:638`; `writer.rs:103`; `envelope.rs:14`, `:18`, `:163`; `session.rs:269`, `:499`, `:504`, `:548`; `pty.rs:130`.
- [x] C10. Fixed in plan Phase 06: `Encode::frame`, `Writer::push_control`, `platform::Signal`. DRY: `Writer::push_raw` and `push_control` are identical; `ToDaemon::frame` and `ToClient::frame` duplicate each other; `Signal` is defined in both `platform/unix.rs` and `platform/windows.rs`.

## Technical debt register
- [ ] T1. No dead-connection detection: unanswered pings never end a connection and pile up in `pending` (`lib.rs:437`), and `Handshaking` has no deadline. A half-open `ssh` route never shows Disconnected. Owner: spec 012 (remote sessions in the UI).
- [ ] T2. Over the cap, `drop_data` discards a half-sent checkpoint; on a link slower than the session's output the client may never receive a whole screen. Owner: spec 012.
- [ ] T3. An unknown enum value (`Status`, `Source`, `StatusAction`) fails decoding and ends the connection; harmless while every 0.x minor breaks, wrong from 1.x. `Request::minor()` returns 1 for every request. Owner: the cycle that declares protocol 1.0.
- [ ] T4. `Daemon::launch` runs on the UI thread at init: `scryned start` (up to 10 s) plus `LAUNCH_WAIT` (10 s) before any window. Owner: the next cycle that touches startup.
- [ ] T5. The daemon panics on thread or fd exhaustion (`expect("a thread starts")`) and has no SIGTERM handling, so a scope stop skips hang-up-then-kill and leaves the socket. Owner: next daemon cycle.
- [ ] T6. Missing tests: loss mid-attach (I5–I7), reconnect after a newer controller (I8), oversized `meta` (I2), control-queue growth (I9), output ordering at exit (I11), a surviving group member (I3), ping and handshake timeouts (T1), an idle timer reset by a short probe connection.
- [ ] T7. `sessions/daemon.rs` 918 lines, `sessions/terminal.rs` 1,218, `workspace/mod.rs` 2,062, `panels/projects/mod.rs` 2,642. Split probing, retire and stop out of `sessions/daemon.rs`. Owner: the next spec that touches each (spec 010 T3 continues).
- [ ] T8. Nothing in this cycle has been built or run on macOS: the bundle script, socket paths, and `poll` on a PTY master (POLLNVAL handling in `pty::wait` and `link.poll_with`, unverified). Owner: the macOS entry under "Toward daily use of scryned" in `TODO.md`; per the project's rule, the other platform's run is a follow-up and does not hold spec 011.
- [ ] T9. Owner checks: R10 `kill -9`, Remote, Logout; arm64 static binaries not run; the `systemd-run --scope` path (Linger=yes) untested. Owner: the developer.

## Go / no-go recommendation
- No-go for declaring spec 011 complete: three R10 rows are unrun, and I4 predicts the Logout row fails.
- Go for committing Phase 05 as it stands, so the improvement phases have a clean base. I13 (Windows) is deferred, not a blocker.
- Before the work is complete, the improvement phases take every open I and C item (plan Phases 06 and 07), and then the owner checks run.

## User gate
- Commit Phase 05 with this review, then review plan Phases 06 and 07, which take the open items, including three spec amendments (R3.1 `daemon.stop`, R6.1 if I4 is confirmed, R7.4 wording).
- If approved: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 011-scryned-plan.md`
- After Phase 07, run the owner checks (R10 `kill -9`, Remote, Logout) and record them in the plan.
