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
access to the design conversation. Project documentation describes the current
design without superseded proposals, historical commentary or research archives.
History resides in sequential specs and Git. Design documents are not subject
to the short spec's word budget.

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
   It defines protected same-user bootstrap on each OS, credential storage,
   revocation, endpoint trust and browser origin policy.
   Multi-user authorization and defense against arbitrary execution already held
   as that OS user are excluded.
4. Authentication identity, client installation/instance identity, terminal
   control ownership and workspace identity have distinct meanings. Untrusted
   clients and malformed requests have bounded resource costs even when
   transport authentication or route access is provided externally.

| Enrollment and access | Contract |
| --- | --- |
| Local bootstrap | A small `scry` ships with every daemon installation and can authenticate locally as the daemon's OS user, then issue client tokens; loopback reachability alone grants no authority |
| Delegation | Authenticated clients can issue tokens for other clients; tokens have labels and individually revocable identities tracked by the daemon |
| Credential lifecycle | The protocol defines secret issuance, protected delivery/storage, listing without exposing secrets, revocation of active connections and the disposition of tokens issued by a revoked client |
| Routes | SSH, Tailscale and container access carry the same protocol; clients use available route adapters; phone clients require neither a desktop helper nor a publicly hosted daemon |
| Endpoints | Loopback-only by default; deliberate private WSS access requires verified TLS and daemon authentication |

## R4 Persistence and editing

1. The lifecycle design makes UI closure, crashes and disconnection independent
   of daemon and session lifetime. It defines suspend, daemon failure and upgrade
   behavior. Reattachment, process restart and agent-conversation resume are distinct.

| Lifecycle | Contract |
| --- | --- |
| Idle daemon | Runs until explicitly stopped, even without terminals or clients; a retired version can drain and exit |
| Startup/sign-out | Manual and on-demand startup are supported; automatic service startup is opt-in where supported. Sign-out survival requires configured, platform-tested deployment |
| Host/container shutdown | Reboot and container shutdown do not preserve live processes |
| Terminal acquisition | Deliberate input atomically acquires a free terminal; an occupied terminal requires explicit Take control. Passive viewing, resizing and reconnect never steal control; uncertain input is never replayed |
| Terminal release | Ownership expires after a short interval since last accepted input; the protocol defines its finite default and expiry races. No connected UIs means no UI retains ownership |
| Exited terminals | Exit status and unresolved attention persist until acknowledged or removed. Final screen/scrollback lasts up to 24 hours within a workspace disk budget; eviction leaves a visible unavailable-history marker |

2. Authoritative saved files remain in the daemon's environment. Clients fetch
   content for responsive editing and save through the daemon. The editing
   contract identifies base, local and remote versions, external agent writes,
   conditional saves, three-way merging and recovery from uncertain save outcomes.
3. Clients checkpoint dirty buffers and merge bases at least every two seconds,
   including continuous typing, without saving authoritative files. Recovery-write
   failures are visible; quotas never silently evict drafts. Edited files restore
   after UI closure or crash. Browser clients disclose unavailable durable storage
   and offer export.
4. Local drafts stay on their originating client; device handoff requires save or
   export. The design defines concurrent editing by agents and multiple UIs, including clients offline
   during changes, deletion, rename or replacement. It states the limits of
   concurrency guarantees against non-cooperating filesystem writers.
5. Reconnecting clients compare the saved base's content hash with the daemon's
   current hash before downloading content or computing a diff. The contract
   defines digest algorithm, exact bytes, revision binding and unstable reads.
   Equal content avoids unnecessary transfer; it neither establishes file identity
   nor bypasses conditional-save checks.
6. Disposable clean-file and preview caches have finite TTLs and byte budgets,
   including embedded resources. The design defines expiry, eviction, validation,
   offline display and unavailable-content behavior. Editing protects dirty
   content and its merge base from disposable-cache eviction.
7. Markdown previews navigate linked workspace documents and render embedded
   images through daemon file services. Relative references use the source's
   workspace location, never its local cache path. The design defines navigation
   history/back/forward, HTML support boundaries, resource loading, external links,
   access scope and active-content isolation from daemon credentials and commands.
8. Files open in preview mode; local changes enter edit mode. Confirmed saves
   return to preview unless newer edits remain. Failed/uncertain saves retain drafts.
   Undo and matching external content/hashes retain edit mode and recovery until
   explicit Save or close/discard. Previews refresh/reconcile without overwriting edits.
9. A preview's idle TTL starts when its last open view closes or navigates away,
   including UI shutdown; reopening suspends that TTL. Cached bytes survive within
   TTL and quota limits. Reopening checks the current hash, reuses matching retained
   content and downloads changed or evicted content.
10. Session restoration alone does not pin ordinary preview content while the UI is absent.
    The cache design defines crash-safe idle timestamps, shared resource references,
    active-view resource bounds and quota eviction. Navigation history retains
    locations independently of cached bytes. Offline previews identify content as
    unvalidated; missing bytes are explicitly unavailable.
11. Markdown preview renders Mermaid blocks as diagrams in the client. The design
    defines supported syntax, rendering limits and visible error/source fallback;
    source text remains editable. Diagram rendering follows the same untrusted-content
    isolation as other previews and updates when the document changes.

| File interaction | Result |
| --- | --- |
| Explicit save | Updates the authoritative workspace file after revision checks; confirmed save of the current draft returns to preview without closing and releases ordinary draft/base recovery data; newer edits remain in edit mode |
| Matching content | Undo or identical external edits never switch modes or discard recovery automatically. Explicit Save writes intended bytes or confirms exact byte equality at a checked revision before completing a no-op; hash equality alone neither completes Save nor resolves an unknown outcome |
| Manual close of edit-mode file | Offers Save, Discard and Cancel; warns about discarding unsaved changes when present |
| Save and close | Only confirmed successful save permits closure, releases recovery data and returns the file to preview caching; conflicts, failures and uncertain outcomes retain the draft |
| Discard and close | Explicitly discards local edits, releases recovery data and returns the file to preview caching; discarded draft bytes never become saved preview content |
| Cancel close | Keeps the edited file and its draft open |
| Manual close of preview | Closes without an unsaved-change warning; last view starts the idle TTL or explicitly releases a deletion-restoration copy |
| Last view closed | Starts the preview idle TTL; other open views keep the resource active |
| Shared views | Closing one view does not discard edits or recovery data still used by another view of the file |
| UI closure/crash | Preserves edit-mode snapshots/bases even with no net differences, pending saves and deletion-recovery records; saved previews follow disposable-cache rules; neither discards drafts nor saves workspace files implicitly |
| External change to preview | Reloads automatically; reconnect validates freshness |
| External change to edit-mode content | Preserves the draft and offers three-way merge preview. Apply merge is explicit and undoable; overlaps require resolution. Saving still requires explicit Save and a fresh revision check |
| Deleted on host | Preview and edit-mode files stay open with available bytes and offer Close or Save and restore. Edit-mode closure retains Save/Discard/Cancel. Restoration uses create-if-absent, never overwrites a replacement, and returns to preview after confirmed save unless newer edits remain |
| Unresolved deletion | Protect available restoration bytes within the recovery quota across UI shutdown/crash until explicit close/discard or confirmed restoration; show storage failures. Incomplete bytes disable restoration with an explanation; failures/uncertainty preserve content |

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
| Files | Identity independent of cache paths; reads, ranges, watches, revisions, content hashes, conditional reads/saves and conflict outcomes; cross-platform paths and metadata; offline reconciliation |
| Preview resources | Document and asset resolution; navigation; scoped access; cache TTLs and byte limits; revalidation and offline behavior; transition to editing and protected recovery data |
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
7. File acceptance scenarios include offline concurrent edits, hash matches/mismatches,
   changes during reads/saves, linked previews/assets, expiry, quota pressure and
   preview-to-edit transitions without draft loss.
8. Preview scenarios cover external changes, edits during refresh, large-file
   back/forward reuse, last-view closure, shutdown/crash and restoration before/after
   expiry, shared assets and quota eviction. Mermaid scenarios cover rendered
   diagrams, document updates and invalid or oversized input.
9. Editor scenarios distinguish manual Save/Discard/Cancel closure from UI
   shutdown and crash recovery. They cover failed/uncertain close-time saves,
   save-to-preview transitions, recovery-write failures and discarded drafts never
   reappearing as authoritative preview content.
10. Deletion scenarios cover preview and edited files, close/restore, missing
    bytes and competing recreation. Undo and identical external writes retain
    edit mode until confirmed explicit Save or explicit close/discard.
