# Spec 012-scryned-design: headless ADE architecture and protocol

## Goal

The deliverable is a coherent architecture and documented application protocol
for a persistent, per-user headless ADE, `scryned`, accessed by thin clients.
This cycle changes documentation only. No executable behavior changes, and no
runtime implementation or UI migration is delivered.

## R1 Product model

1. The architecture describes one developer using several clients, including
   simultaneous connections and switching devices. Each client can connect to
   several independent daemons on desktops, laptops, remote hosts such as EC2,
   and containers. Daemons do not communicate with one another.
2. Native Linux, Windows and macOS have equal standing in the daemon and desktop
   client architecture. WSL does not substitute for native Windows. The protocol
   supports independently implemented clients, including browser and phone UIs;
   delivering a phone UI is outside this cycle.
3. `scryned` owns projects, terminal and agent processes, target-environment launch
   behavior, Git operations, search, file listings and I/O, watches, status and
   attention. Agents remain existing tools running in their own environments;
   the daemon is not a replacement agent harness.
4. Clients own presentation, interaction, layout, editor buffers and undo, local
   recovery caches, and conflict/merge presentation. Local and remote work use
   the same service contracts. The architecture assigns shared client-library
   responsibilities explicitly so UI implementations do not invent recovery policy.

| Term | Meaning |
| --- | --- |
| Workspace | The persistent environment managed by one per-user `scryned` in a host or container, containing multiple projects; its identity survives daemon restarts independently of process survival |
| Project | A named grouping of folders, repositories, terminal sessions and agent sessions within a workspace |
| UI window/layout | A client presentation of one or more workspaces; not itself a workspace |

Several clients can present the same workspace concurrently, and one client can
present several workspaces. Workspace identity is distinct from the current
daemon process and the route used to reach it.

## R2 Deliverables

| Artifact | Contents |
| --- | --- |
| `docs/daemon-architecture.md` | Current ownership, topology, lifecycle, persistence, platform boundaries, connection routes, security and editing design |
| `docs/scryned-protocol.md` | Normative application protocol, schemas or field tables, state transitions, limits, examples and extension rules |
| `specs/012-scryned-design-questions-YY.md` | Numbered design questions, inline recommendations, consequences and explicit developer decisions |
| `specs/012-scryned-design-final-review.md` | Completeness review, traceability, implementation differences and behavioral acceptance matrix |
| Existing project documentation | Consistent terminology and direction in the glossary, requirements, decisions, design, handoff, README and TODO where affected |

The architecture and protocol reference have enough detail to implement without
access to the design conversation. Historical rationale and alternative choices
have a distinct home from normative requirements. Design documents are not
subject to the short spec's word budget.

## R3 Connections and security

1. The application protocol uses WebSocket and JSON-RPC 2.0. Its reference defines
   the JSON-RPC profile, initialization, method and event namespaces, errors,
   correlation, notifications and batch handling. Binary payload transport and
   its association with operations and streams are explicit.
2. All clients and hosts use the same application semantics. The design defines
   endpoint discovery and access through local connections, SSH, Tailscale and
   Docker/Podman, including browser limitations and any required helpers. Helpers
   carry connections without owning durable sessions or introducing alternative RPC semantics.
3. The security model grants authenticated clients the daemon user's authority.
   It defines credential provisioning, storage, revocation and endpoint trust;
   loopback defaults; protected remote access; and browser origin policy.
   Multi-user authorization and defense against arbitrary execution already held
   as that OS user are excluded.
4. Authentication identity, client installation/instance identity, terminal
   control ownership and workspace identity have distinct meanings. Untrusted
   clients and malformed requests have bounded resource costs even when
   transport authentication or route access is provided externally.

## R4 Persistence and editing

1. The lifecycle design makes UI closure, crashes and disconnection independent
   of daemon and session lifetime. It separately states behavior for idle,
   suspend, logout, daemon failure, upgrade, host reboot and container shutdown.
   Reattachment, process restart and agent-conversation resume are distinct.
2. Authoritative saved files remain in the daemon's environment. Clients fetch
   content for responsive editing and save through the daemon. The editing
   contract identifies base, local and remote versions, external agent writes,
   conditional saves, three-way merging and recovery from uncertain save outcomes.
3. Unsaved edits are periodically persisted to a local recovery cache without
   silently saving them to the authoritative file. The design specifies recovery
   identity and base content, autosave loss bounds, write-failure reporting,
   retention, deletion and restoration after a client crash.
4. Recovery on the same device is distinguished from switching devices; local
   drafts do not imply cross-device draft synchronization. The design defines
   behavior when two clients edit the same file and when files are deleted,
   renamed or replaced. It states the limits of concurrency guarantees against
   non-cooperating filesystem writers.

## R5 Protocol completeness

Each contract below identifies its authority, state transitions, success and
failure outcomes, recovery rules and resource bounds.

| Contract | Required coverage |
| --- | --- |
| Identity and versions | Workspace and daemon incarnation; session, client, request, operation, stream and subscription identity; capabilities; compatible evolution and refusal |
| Requests | Accepted versus completed; cancellation; deadlines; retry classification; deduplication lifetime; unknown outcomes; errors after side effects |
| State synchronization | Initial snapshot and subsequent events; revisions; pagination; missing history; reconnect and resynchronization |
| Terminal lifecycle | Create, attach, detach, end, exit retention and discovery; explicit takeover versus conditional reacquisition; input and resize authority |
| Terminal reconstruction | Checkpoint identity, completion, replacement and interruption; output continuity; unsupported terminal features; uncertain input delivery |
| Shared state | Project/session metadata, status, attention and acknowledgments; shared versus per-client ownership; concurrent mutations |
| Files | Identity independent of cache paths; reads, ranges, watches, revisions, saves and conflict outcomes; cross-platform paths and metadata |
| Streams and resources | Binary encoding; ordering; flow control; cancellation; fair scheduling; memory accounting including checkpoints and input; per-client and daemon limits |
| Workspace services | Git, search, listings, monitoring and preview resources; common operation/subscription patterns; future extension boundaries |
| Availability | Handshake and heartbeat deadlines; transient loss; sleep/wake; helper failure; startup, stop and upgrade behavior on each supported OS |

Terminal and file-editing contracts have concrete wire examples, including
failure and reconnect sequences. Other service families have ownership and
extension contracts; a complete catalog of every future Git or search command
is not required.

## R6 Acceptance

1. All R1–R5 topics map to document sections and explicit decisions. Unanswered
   questions remain visibly unresolved and prevent acceptance of the affected
   contract; recommendations alone are not decisions.
2. The acceptance matrix describes setup, operation/interruption, expected
   observations and responsible component for each behavioral scenario. It
   covers multiple clients and daemons, mixed operating systems, uncertain
   requests, stalled streams, takeover, checkpoints, editing conflicts and cache recovery.
3. A second-language client can be designed from the protocol reference alone.
   WebSocket framing, JSON-RPC envelopes, binary streams and application
   lifecycle rules are distinguished. Examples agree with the documented
   schemas and include unsupported and malformed requests.
4. The review distinguishes inherited 011 behavior, retained guarantees,
   superseded decisions and implementation gaps. Each gap has evidence,
   severity, status and an owner. Existing unresolved acceptance checks are
   not represented as passed by documentation changes.
5. Cross-document contradictions and broken local links are resolved. The
   review states whether the design is sufficient to author the subsequent
   implementation spec. Implementation planning and execution belong to that
   later cycle; this deliverable contains no phased code-fix plan.
6. The design assigns `scry` the role of exercising daemon services before a
   major UI migration. Its acceptance matrix includes CLI scenarios and an
   independent second-language client, so the future implementation can be
   validated without relying on the existing Scryne UI.
