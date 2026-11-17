# Spec 011-scryned: the workspace daemon and its protocol

## Goal

`scryned`, a per-user daemon on each machine or container, owns that environment's terminal and agent sessions. Sessions keep running when the UI closes, crashes or loses its connection, and reattach with the same process and screen. One versioned protocol connects a client to a daemon over a local socket or over any command that carries a byte stream, such as `ssh` or `docker exec`, so a client can hold connections to daemons on several machines at once. In this cycle the UI runs all its sessions on the local daemon, and the `scry` command-line client reaches local and remote daemons. Files, Git and watches stay in the UI.

## R1 Components

1. | Part | Contains | Never depends on |
   | --- | --- | --- |
   | `scryne-protocol` crate | Envelope, messages, version rules, IDs, encoding and decoding | GPUI, PTYs, sockets |
   | `scryne-client` crate | Client state for connections to one or more daemons keyed by workspace ID: handshake, requests and replies, attach offsets, controller, reconnect timing. It takes received bytes and the time, and returns bytes to send and events | GPUI, sockets, processes, threads, clocks |
   | `scryne-transport` crate | I/O for Rust clients: the local socket, command transports, timers | GPUI |
   | `scryned` binary | The daemon, the stdio bridge, `start`, `stop` and `version` (R8) | GPUI, WebKit, themes |
   | `scry` binary | The command-line client (R8), built on `scryne-client` | GPUI, WebKit, themes |
   | Scryne UI | A client built on `scryne-client` | PTYs |
2. On Linux, `scryned` and `scry` are static (musl) binaries per architecture, so the same files run on a host and in a container. On macOS both are installed beside the UI executable, and the UI starts that `scryned`.
3. Every operation the UI performs on a session is a protocol request that `scry` can also make.
4. `scryne-protocol` and `scryne-client` build for `wasm32-unknown-unknown`, and the build checks it, so a non-Rust UI can use them with its own I/O.

## R2 Envelope

1. The envelope never changes in any protocol version. Each side first writes a preamble: the 6 bytes `SCRYNE`, then the envelope version as a big-endian `u16` (1). Frames follow:

   | Field | Size | Meaning |
   | --- | --- | --- |
   | length | `u32` BE | Bytes after this field, at most 1 MiB + 5 |
   | type | `u8` | 0 control, 1 data; 2–127 must be understood; 128–255 may be ignored |
   | stream | `u32` BE | 0 for control; a stream ID for data |
   | payload | length − 5 | A UTF-8 JSON object for control; raw bytes for data |

2. A frame of a type below 128 that the receiver does not know, or a malformed frame, ends the connection with a `protocol-error` control message first where possible.

## R3 Handshake and versions

1. After the preamble the client sends `hello` and the daemon answers `welcome` or `refuse`. Neither side sends anything else first. `hello`, `welcome`, `refuse`, `daemon.retire` and `daemon.stop` keep their fields and meaning in every version.

   | Message | Fields |
   | --- | --- |
   | `hello` | `protocol {major, minor}`, `client {name, version}`, `client_id` (a UUID kept per UI install), `role` (`ui` or `cli`), `capabilities` |
   | `welcome` | `daemon {version, build, protocol {major, minor}}`, agreed `protocol {major, minor}`, `workspace {id, host, user, os, arch}`, agreed `capabilities` |
   | `refuse` | `code`, `message`, `daemon {version, build, protocol {major, minor}}`, `workspace {id, host}`, `update` (`client` or `daemon`), and `sessions`: each one's ID, `meta`, argv and PID |
   | `daemon.retire` | Sent after `refuse`. The daemon takes no new sessions, replies with its session count, closes the connection, and exits when its last session ends and its last connection closes |

2. A protocol version's compatibility level is its major, or `0.<minor>` while the major is 0:

   | | Protocol 0.x | Protocol 1.0 and later |
   | --- | --- | --- |
   | Compatible when | Major and minor match | Majors match; the agreed minor is the lower |
   | A change that breaks | Next minor | Next major |
   | A change that only adds | Next minor | Next minor |
   | Level in the socket name | `p0.8` | `p1` |

   Protocol 0.1 is the first version and 1.0 the first public one. When levels differ the daemon refuses, `update` names the side with the lower version, and the connection then accepts only `daemon.retire` and `daemon.stop`. The binary's patch number never affects compatibility.
3. A receiver ignores unknown fields. A request it does not know gets `error {code: "unsupported"}`; the connection stays open. Neither side sends a message newer than the agreed minor or a capability outside the agreed set.
4. Each daemon speaks one level. The local socket's name carries it (R6.1), so daemons of different levels run side by side and neither replaces the other. A retired daemon keeps its sessions running to their end.
5. A refusal reaches the person in words, built from `refuse` and the client's own version: "This Scryne 0.9.0 speaks scryned protocol 0.9; ubuntu runs scryned 0.8.3 (protocol 0.8). Update ~/.local/bin/scryned on ubuntu." When `sessions` is not empty it adds "3 sessions are still running on scryned 0.8.3." The UI shows both sides' versions in the workspace's tooltip. `scryned version` prints the binary version, protocol major.minor and envelope version.

## R4 Messages

1. Control messages carry `"t": "<name>"`. Requests carry an `id`, unique per connection; each request gets exactly one reply with that `id`, `ok` with a result or `error {code, message}`; a result too large for a frame is `error {code: "too-large"}`. Events carry no `id`.
2. Version 0.1:

   | Message | Kind | Content |
   | --- | --- | --- |
   | `session.create` | request | `session_id` (UUID), argv, cwd, env, size (1×1 to 2,000×1,000 cells; otherwise `invalid`), `watch` (spec 006 watch rules), `setup` (`agent`, `command`, `monitor`), `meta` → the session |
   | `session.list` | request | → every session: ID, argv, cwd, PID, size, status, exit, `meta`, controller |
   | `session.attach` | request | `session_id`, `mode` (`control` or `view`) → a stream ID; the checkpoint follows on that stream (R5.4) |
   | `session.detach` | request | Stream ID |
   | `session.resize` | request | Size, within `session.create`'s bounds; controller only |
   | `session.end` | request | Hang up the process group, then kill it after 3 s |
   | `session.status` | request | `mark-read`, `dismiss`, `clear` or `start-agent` (spec 006, spec 010 R4) |
   | `session.clear` | request | Clears the screen and scrollback as Clear Terminal does (spec 009 R5.4); every attached client gets a fresh checkpoint |
   | `session.meta` | request | Replace `meta` |
   | `session.changed` | event | Status, unread, title, cwd, controller, exit |
   | `session.created`, `session.removed` | event | To every connection; `session.removed` after the session's output already queued for it |
   | `daemon.stop` | request | Without `confirm`: the sessions it would end. With `confirm`: ends them and exits. With `confirm` and `sessions`, the IDs the person was shown: a daemon holding any other session replies `error {code: "changed"}` and stops nothing |
   | `ping` | request | Keepalive, every 15 s while idle |

3. `meta` is a JSON object of at most 4 KiB the daemon stores and returns without reading it: the UI keeps label, icon, profile and project there. A larger one is `invalid`.
4. Terminal input is data frames from the controller on its attach stream. Output is data frames from the daemon whose payload starts with the `u64` BE output offset of its first byte.

## R5 Sessions

1. The daemon owns each session's PTY, process group, size, a headless emulator with 10,000 rows of scrollback, OSC 7501, 3008, 7 and 133 parsing, watch rules and status (spec 006). Status and unread are the daemon's; every client sees the same.
2. A session's ID is the UUID it receives as `SCRYNE_SESSION_ID`.
3. Reading a PTY never waits on a client.
4. On attach, the daemon takes a checkpoint and the current output offset in one step, then sends the checkpoint and every later output byte. The checkpoint is a byte sequence that, written to a fresh emulator of the session's size, reproduces the screen, scrollback, cursor, attributes, alternate screen, mouse, bracketed-paste, keypad and keyboard modes, title and cwd. The client drops output below the offset it already has.
5. The newest `control` attach is the controller; the previous controller becomes a viewer and gets `session.changed`. Viewers see output and send neither input nor resizes. After a reconnect, a client that was controller attaches as controller only when no other client controls the session.
6. A client never resends input after a reconnect.
7. Each connection queues at most 4 MiB, control frames and output together, and holds only the latest unsent `session.changed` of each session. A client over that has its queued output dropped and, once it drains, receives a fresh checkpoint; one over it in control frames alone is disconnected.
8. Output reaches attached clients byte for byte, including sequences the daemon's emulator does not model, such as kitty graphics. A checkpoint restores only what the emulator models.
9. The daemon's emulator answers the terminal queries it models, such as device attributes and cursor position. The controller answers only colour (OSC 4, 10, 11), clipboard (OSC 52) and pixel-size queries, from its own theme, clipboard and cell size, as input. With no controller, those three get no reply.

## R6 Transports and workspaces

1. Local transport: a Unix socket, `scryned-p<level>.sock` (`scryned-p0.8.sock`, `scryned-p1.sock`), in the runtime directory: `$SCRYNE_RUNTIME_DIR`, else `<state dir>/run`, which logging out does not remove. The directory is mode 0700 and the socket 0600; the daemon refuses a peer whose UID differs from its own. `scripts/scryne-dev.sh` sets its own runtime directory, so a development copy has its own daemon.
2. Command transport: an argv whose stdin and stdout carry the protocol, with stderr kept for diagnostics. `scryned connect --stdio` is the far end: it starts the daemon if none answers (R7.1), then copies bytes between stdio and the socket. Shorthands expand to commands:

   | Shorthand | Command |
   | --- | --- |
   | `ssh: host` | `ssh -T host ~/.local/bin/scryned connect --stdio` (the remote shell expands `~`) |
   | `docker: name` | `docker exec -i name scryned connect --stdio` |
   | `podman: name` | `podman exec -i name scryned connect --stdio` |

   `--scryned PATH` replaces the far side's `scryned` path in any shorthand.

3. Each daemon keeps a workspace ID (a UUID) in its state directory and reports it in `welcome`. Two routes that reach one daemon are one workspace.
4. One connection carries everything. The writer sends control frames first, then data in chunks of at most 64 KiB taken in turn from each stream, so a control frame or keystroke waits behind at most one chunk.
5. `scryned` writes logs to stderr or its log file, never to the protocol stream.

## R7 Lifecycle

1. No daemon is started by hand: the UI, `scryned start` and `scryned connect --stdio` start it when none answers, so the first connection to a machine or container after a boot or restart starts it. It starts detached: its own session, no inherited terminal, logging to `<state dir>/scryned.log` (rotated at 10 MB), and on Linux inside `systemd-run --user --scope` when `loginctl show-user` reports `Linger=yes`, otherwise under `setsid`. Without linger, when logind has `KillUserProcesses=yes`, `scryned start` and the UI warn that logging out ends every session and name `loginctl enable-linger`. Concurrent starts produce one daemon.
2. Closing the UI or losing a connection never ends a session. The daemon exits only when stopped, or after 10 minutes with no sessions and no connections.
3. `scryned stop` lists the sessions it will end and needs `--yes` or a typed confirmation. The UI's **Stop scryned…**, on the status bar's scryned item and in a refusal, asks the daemon for the same list and shows it before ending them.
4. Nothing stops or replaces a running daemon unasked, including one of another level.

## R8 CLI

| Command | Does |
| --- | --- |
| `scryned start`, `stop`, `version` | R7, R3.5 |
| `scryned connect --stdio` | R6.2 |
| `scry ls` | Lists sessions |
| `scry new [--cwd DIR] -- ARGV` | Creates a session and prints its ID |
| `scry attach ID` | Attaches the current terminal as controller; `Ctrl+]` detaches |
| `scry stop`, `scry version` | As `scryned`'s, through a connection; `version` shows both sides |
| `scry retire` | Sends `daemon.retire` to a daemon of another level, after listing its sessions |

Every `scry` command and `scryned stop` take `--via ARGV…` (a command transport) or `--ssh HOST`, `--docker NAME`, `--podman NAME`, with `--scryned PATH`.

## R9 The UI

1. The UI connects to the local daemon at launch, starting it if needed, and runs every terminal and agent session there. It owns no PTY.
2. At launch, a saved session the daemon still holds reattaches with its process and screen. One the daemon lacks restores as it does today, with its banner.
3. On connection loss, a session's tab keeps its last screen, shows "Disconnected: reconnecting" and takes no input. The UI reconnects after 1, 2, 5, 10, then every 30 s, and reattaches.
4. Status, unread and Inbox rows come from `session.changed`. Mark read, Dismiss and Clear status are `session.status` requests.
5. At launch the UI also sends `hello` to every socket of another level in the runtime directory. A refusal shows R3.5's message and offers **Retire old scryned**, which sends `daemon.retire`, and **Stop scryned…** (R7.3).

## R10 Acceptance

| Check | Passes when |
| --- | --- |
| UI killed with `kill -9` during a working Claude Code turn | Relaunch shows the same PID; the screen matches; the turn's later output is there |
| Restore fidelity | For recordings of Claude Code, Codex, vim, less and a shell with scrollback, a checkpoint replayed into `alacritty_terminal` gives the same grid, cursor, modes and scrollback as the raw recording |
| Remote | `new`, `ls`, `attach` work over `ssh` to the other machine and `docker exec` to the devbox; killing the transport and attaching again finds the session running |
| Versions | Test daemons at protocol 0.x minor + 1 and at major + 1 refuse with `update: client` and list their sessions; at 1.x minor + 1 the agreed minor is the lower; a patch difference connects; after `daemon.retire` the old daemon refuses new sessions, keeps its old ones and exits after the last ends |
| Logout | On a host with linger off and `KillUserProcesses=no`, a session survives logging out of SSH |
| Slow client | A client that stops reading for 60 s while a session prints continuously leaves daemon memory bounded and other sessions' keystroke echo under 20 ms |
| Unknown request | `error unsupported`, connection kept |
| Two starters | One daemon |
