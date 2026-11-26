# Spec 013-scryned: scryned 0.2, the shared client core and scry commands

## Goal

`scryned` serves application protocol 0.2 as defined in
[the protocol](../docs/scryned-protocol.md) and
[daemon architecture](../docs/daemon-architecture.md). A shared, I/O-free
client core speaks it, and `scry` exposes every daemon service as a scriptable
one-shot command. The full-screen TUI, client editing and previews are outside
this spec.

## R1 Daemon

1. `scryned` serves protocol 0.2 only. It has no other protocol, listener or
   compatibility path.
2. The daemon implements core 0.2 as the protocol reference states it:

| Contract | Scope |
| --- | --- |
| Transport and trust | Loopback WSS with a generated key and protected endpoint descriptor; configurable extra listen addresses, such as a container interface behind a published port; `scryne.rpc` subprotocol; Origin allowlist; heartbeat; binary stream frames with credit; private WSS with a certificate and key named in daemon settings |
| Credentials | `scryned token new/list/revoke`; `credential.issue/list/revoke`; every token independent, with full authority |
| Operations | Durable admission, deduplication, retention, lookup, cancel and acknowledgment |
| Shared state | Snapshots, pages, journal events and resynchronization for project, root, profile, session, repository and attention rows |
| Workspace services | Roots, projects, session membership, launch profiles with the captured login environment, attention actions and reports (including OSC 9, OSC 777 `notify` and OSC 99 notifications, and `WatchRule` patterns), Git reads, name and text search, daemon settings |
| Terminals | Create, resume, attach, `screen-v1` checkpoints and updates, scrollback, input streams with credit as flow control only and every sent byte reported as delivered or refused, control leases, takeover, resize, end, remove and exit retention |
| Files | Locate, stat, ranged conditional reads that hash the file once per read, watches, uploads and conditional saves in replace and create mode, with retained recovery; replace through a final symlink or reparse point updates its target when the target is inside a registered root and is refused otherwise; create never follows a link; daemon writers serialize on the resolved native target |
| Read scopes | `scope.open/resolve/close` and scoped reads |
| Availability | Inspect, confirmed stop, retire and drain; every limit key enforced and advertised |

3. Named extensions (`git.write-v1`, `terminal.clipboard-v1`,
   `file.snapshot-v1`) and the editor methods `file.mkdir/rename/delete` are
   outside this spec.
4. Linux, macOS and native Windows have equal standing for the daemon's PTY,
   process, filesystem and protected-storage adapters.

## R2 Shared client core

1. The core implements the connection state machine, heartbeat and reconnect,
   state synchronization, operation outcomes with durable pending-operation
   records, terminal reconstruction, input control and the `light` profile's
   whole-file save with a side-by-side choice on conflict. The `light` profile
   keeps no draft; it records each submitted save through the host adapter
   until the outcome is known. When storage is refused, it still sends the
   save and tells the user the outcome will not survive a restart.
2. It holds connections to several daemons at once, keyed by workspace
   identity.
3. It owns no sockets, threads, clocks, storage or rendering, and builds for
   native targets and `wasm32-unknown-unknown`. A host adapter supplies those.
4. The Rust core compiled to WebAssembly is the core an Electron client runs.
   A Node host of that build connects, synchronizes, attaches, sends input and
   resolves a save conflict against a real daemon.

## R3 scry commands

| Group | Commands cover |
| --- | --- |
| Access | Login to a connection profile, switching profiles, issuing, listing and revoking tokens |
| Sessions | List, create by launch profile or argv, attach, resume, rename, end, remove |
| Attention | Inbox, mark read, dismiss, clear and dismiss all, each bound to an observed revision; hook reports |
| Projects | Roots and projects: add, list, change and remove |
| Files | Locate, stat, directory listing, read, watch, download (`get`), conditional save in replace and create mode (`put --rev`), and `edit` |
| Git and search | Discover, status, diff, log, worktrees, name search and text search jobs with cancellation |
| Operations | Lookup, cancel and acknowledge |
| Daemon | Version, inspect, confirmed stop and retire |

1. Commands reach local, SSH, Docker/Podman and private WSS daemons through
   connection profiles, with the same messages on every route.
2. `scry attach` attaches one session interactively. Deliberate input acquires
   control, refused and uncertain input is reported and never resent, and
   `Ctrl+]` detaches.
3. Output is line-oriented. Exit status distinguishes success, failure with no
   effect and unknown outcome; an unknown outcome prints its operation ID.
4. Mutations that need a revision take the revision the user observed and never
   look one up silently.
5. `scry login --docker <container>` and `--podman` run `exec` once to read
   the endpoint descriptor and mint a token. The profile then connects to the
   container's published WSS port if it names one, and otherwise through the
   exec bridge. No container route uses SSH.
6. `scry edit <file>` downloads the file, runs `$VISUAL` or `$EDITOR` on the
   copy, and saves it with the downloaded revision. On conflict it keeps the
   copy and prints both revisions.
7. Every daemon service a UI uses, except rendering, has a command.

## R4 Workspace

1. The Rust workspace builds `scryned`, the client core, `scry` and their tests,
   and nothing else. The GPUI application is not part of it.
2. Continuous integration runs the project verification on Linux, macOS and
   Windows for every push.

## R5 Acceptance

1. Every row of the
   [012 acceptance matrix](012-scryned-design-final-review.md#behavioral-acceptance-matrix)
   whose responsible component is the daemon, a route adapter or the CLI passes
   on Linux (x86-64 and arm64) and macOS. Rows for client editing, preview
   caches and rendering are outside this spec.
2. On native Windows, `scryned` and `scry` pass a written manual test that
   lists its install prerequisites and covers starting the daemon, launching
   a terminal, typing commands, editing and saving a file, and running an
   agent CLI. `scry` on Windows passes as a client of Linux and macOS daemons
   over SSH and private WSS. Any other row not run on Windows is recorded as an
   evidence gap.
3. An independent light client in TypeScript on Node, using only standard
   WebSocket and JSON facilities and built from the protocol reference alone,
   produces the same observations as `scry` for A04.
4. Each implementation gap in the
   [012 gap register](012-scryned-design-final-review.md#implementation-differences-and-inherited-debt)
   that this spec covers is closed with evidence.
