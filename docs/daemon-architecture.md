# Scryne UI and daemon architecture

## Current design scope

This is the target architecture for
[012-scryned-design](../specs/012-scryned-design-spec.md). It describes service
boundaries and product behavior, not a claim that the runtime implements them.
`scry` exercises daemon services before a major UI migration; an independent
second-language client exercises the same contract without Rust internals.
UI framework selection, container provisioning and a replacement agent harness
are outside this design.

## Workspace model and clients

`scryned` is a persistent, per-user, rootless headless ADE. A developer can use
several clients simultaneously or switch devices. Each client can connect to
several independent daemons. Native Linux, Windows and macOS have equal
standing; WSL is another execution environment, not a substitute for Windows.
Browser and phone clients use the same application semantics.

| Term | Meaning |
| --- | --- |
| Workspace | Persistent environment managed by one per-user daemon on a host or in a container; contains multiple projects |
| Workspace identity | Durable random identity, independent of route, hostname, process ID and daemon incarnation |
| Project | Named grouping of folders, repositories, terminal sessions and agent sessions in a workspace |
| UI window/layout | Client presentation of one or more workspaces |
| Daemon incarnation | Identity generated for each daemon process; changes invalidate process-scoped handles |
| Client installation / instance | Persistent installation identity / one running client; neither grants authority |
| Authentication identity | Individually revocable token identity; separate from installation, connection and terminal ownership |

```mermaid
flowchart LR
    L["Laptop client"]
    D["Desktop client"]
    P["Phone or browser client"]
    W["Desktop workspace: scryned"]
    E["Remote host workspace: scryned"]
    C["Container workspace: scryned"]
    L <-->|WebSocket / JSON-RPC| W
    D <-->|WebSocket / JSON-RPC| W
    P <-->|WebSocket / JSON-RPC| W
    L <-->|WebSocket / JSON-RPC| E
    L <-->|WebSocket / JSON-RPC| C
```

Daemons do not communicate with one another. Combined client views do not imply
file replication or cross-workspace transactions. `/src/project` on a host and
in a container are different locations. Workspace identity accompanies paths
and labels wherever ambiguity is possible. Copying a workspace's state to make
an independent environment requires a new workspace identity and credentials;
restoring the same environment retains its identity.

## Authority and service boundaries

| Component | Authority and responsibilities |
| --- | --- |
| Daemon | Projects, terminal/agent processes, target-environment launch resolution, terminal model/output, Git, search, listings, file I/O, watches, status and attention |
| Presentation client | Rendering, input, layout, editor buffers/undo, conflict presentation, navigation and preview rendering |
| Shared client core | Connection/synchronization state machines, request outcomes, reattachment, cache/recovery policy, revision checks, refresh generations and close transitions |
| Client platform adapter | Network/helper I/O, clocks, credential and recovery storage, render isolation; executes effects requested by the I/O-free core |
| Connection adapter | Opens a verified route and transports the application connection; owns no durable workspace or session |
| Daemon platform adapter | Native PTY/process containment, service lifecycle, filesystem identity/replace/watch behavior and protected state storage |

```mermaid
flowchart TB
    UI["Client: views, editor buffers and undo"]
    Core["I/O-free client core: synchronization and recovery policy"]
    IO["Client adapters: routes, credentials and local storage"]
    Cache["Client-owned previews and protected drafts"]
    D["Daemon: workspace services and authoritative state"]
    OS["Daemon platform adapters"]
    Files["Saved workspace files"]
    P["Terminal and agent processes"]
    UI <--> Core
    Core <--> IO
    IO <--> Cache
    IO <-->|WebSocket / JSON-RPC| D
    D <--> OS
    OS <--> Files
    OS <--> P
```

The shared core defines policy independently of GPUI and OS I/O. A different
client library implements the same documented state machines; each UI does not
invent its own retries, draft eviction or conflict rules. Local work uses the
same services as remote work, including revision-checked saves.

Existing agent tools retain their own authentication, configuration and execution
policy. The daemon launches them in their workspace environment and observes
terminal output, hooks and files. It does not orchestrate their conversations.
Launch paths, shell, environment and permissions are resolved at the daemon;
a client's filesystem path is never assumed to exist there.

| Service | Shared state and boundary |
| --- | --- |
| Projects and sessions | Stable IDs and revisioned metadata; simultaneous changes use expected revisions, not last-arriving overwrite |
| Status and attention | Daemon monitoring continues without a UI; unread/attention acknowledgments are shared and identify the observed revision so new attention is not cleared accidentally |
| Git and search | Execute against daemon-side repositories/files; bounded operations, progress/cancellation and results independent of UI lifetime |
| Listings and watches | Paginated snapshots and revisioned subscriptions; missing event history requires resynchronization |
| Files and preview resources | One file service for reads, ranges, hashes, resolution and conditional saves; previews get scoped reads through the client broker |
| UI state | Focus, layout, navigation, editor modes, undo and drafts are client-local; they are not shared acknowledgments or workspace metadata |

Disconnected workspace state is visibly stale. Its retained layout and dirty
buffers remain accessible even when live project lists exclude the workspace.
Service requests distinguish accepted work from completed work. Cancellation
and a missing reply do not imply rollback. The wire reference specifies method
schemas, operation retention, pagination, stream accounting and resynchronization.

## Connections and endpoint discovery

[WebSocket](https://www.rfc-editor.org/rfc/rfc6455.html) supplies message framing;
[JSON-RPC 2.0](https://www.jsonrpc.org/specification) supplies envelopes and
correlation. The [application protocol](scryned-protocol.md) defines authentication,
initialization, versions, capabilities, operations, events and binary streams
above them. A route never
substitutes a different RPC dialect. Terminal/file bytes use bounded binary
streams associated with application operations, rather than JSON text encoding.

| Route | Discovery and connection |
| --- | --- |
| Local native | `scry` or the platform adapter reads the protected endpoint descriptor; starts a missing daemon through the configured launcher and connects to loopback WSS |
| SSH | Verify the SSH host using the user's SSH configuration; tunnel to the target's loopback endpoint or use a byte bridge to that endpoint, without allocating a transport PTY |
| Docker / Podman | Explicitly select an existing container and daemon OS user; an exec helper bridges to that user's endpoint inside the container, with no transport PTY |
| Private network / Tailscale | Explicit WSS URL with verified TLS and daemon token; network access policy is an additional boundary, not enrollment |
| Browser | Connect directly to an allowed WSS endpoint with browser-trusted TLS; SSH/container access needs a native route implementation or a deliberately configured local helper |
| Phone | Any available native route adapter or private WSS, including over Tailscale; no desktop helper or public daemon is required |

The protected descriptor records workspace ID, daemon incarnation, protocol
versions, endpoint URL and local TLS public-key pin. A user-owned lock serializes
startup; a stale descriptor alone never authorizes killing a process. Discovery
checks the authenticated workspace identity. A mismatched identity or TLS key
requires an explicit endpoint-trust update, never silent credential forwarding.
A remote `scry` can deliver connection metadata over an authenticated SSH or
container administration channel. A reusable profile binds route, expected
workspace and endpoint trust, not merely an IP address.

The daemon defaults to loopback-only WSS. Local native clients pin its generated
certificate through the protected descriptor before sending a credential.
Private WSS exposure is deliberate, with a trusted certificate or an explicitly
provisioned native-client pin; disabling verification is not a connection mode.
Browsers require certificates their platform trusts. SSH host verification or
container access does not remove daemon authentication.

Byte bridges carry the same TLS/WebSocket connection. A browser-facing helper
that terminates a connection exposes a protected loopback WSS endpoint, checks
origins and authenticates its client, and verifies the onward endpoint. It
forwards the same application messages, owns no durable sessions, and exposes
no general command proxy. Provisioning a route/helper is explicit. Failure of a
helper disconnects clients and cancels its transient transfers, not terminals.
No connection helper or client silently installs or replaces a running daemon.

## Security and credentials

Authenticated clients have the daemon user's authority, including issuing
credentials, running tools and accessing that user's files. There is no
multi-user role system. The threat model covers other local users, unintended
network clients, malicious preview content, malformed input and resource
exhaustion. Arbitrary execution already held as the daemon's OS user, a hostile
administrator and compromise of a trusted client application are outside it.

### Protected same-user bootstrap

Daemon settings and state use a `scryned` namespace, separate from the Scryne
client's `scryne` settings, layout, caches and recovery. The daemon owns its
workspace metadata, credential verifiers and bootstrap/TLS secrets; each client
owns its connection profiles and issued bearer tokens. The
[protocol's path contract](scryned-protocol.md#routes-and-trust) defines platform
locations and `SCRYNED_*` overrides. Discovery metadata resides in the daemon's
protected state runtime directory; client settings overrides do not redirect it.

Every daemon installation includes a small `scry`. The daemon creates a random
256-bit bootstrap secret in its protected state directory. `scry` reads it as
the same OS user and authenticates over the pinned loopback WSS endpoint, using
the same protocol as other clients. Separate bootstrap IPC is unnecessary.
The bootstrap secret is accepted only on the loopback listener without a
browser Origin; remote clients receive ordinary issued tokens.

| Platform | Bootstrap and durable state protection |
| --- | --- |
| Linux / macOS | User-owned directory mode 0700; secret/key files mode 0600; owner checks and exclusive creation; reject symlink traversal and unsafe parent directories |
| Native Windows | User-owned application state directory with a protected DACL granting the daemon user's SID access, without inherited grants to other ordinary users; validate owner/ACL and reject reparse-point redirection |
| Container / WSL | Apply the native rules inside that environment; map the intended user explicitly and do not expose secret files through shared/public mounts |

Protection is checked through opened handles, including parent ownership and
replacement, rather than a check followed by an unchecked reopen. If the
filesystem cannot enforce the required protection, bootstrap fails closed.
Windows files support explicit
[access controls](https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights).
The TLS private key and descriptor receive the same directory protection.
Loopback reachability, a claimed username or a workspace ID grants no authority.

### Issuance, storage and revocation

Local `scry` and authenticated clients can issue labeled 256-bit random bearer
tokens. The daemon stores a verifier, token ID, label, creation time and issuer
ID, not recoverable token secrets. The issuance result reveals the secret once;
listing never does. Labels are descriptive, not unique security identifiers.
Delivery uses the authenticated connection and explicit copy/export or a
protected file. Tokens never enter URLs, command-line arguments, ordinary logs,
preview resources or diagnostic dumps. Lost issuance responses are recovered by
revoking the identified issuance and issuing a replacement, not listing secrets.

Native clients store tokens in OS credential storage, falling back only to
explicitly protected same-user files. A browser keeps a token in memory unless
the user chooses persistent storage in the trusted application origin; preview
origins never share it. Browser storage does not defend against script execution
in that trusted origin. Clearing/revoking credentials does not discard drafts.

Revocation is durable, denies new authentication, closes active connections for
that token and releases their terminal control. Accepted side effects remain
subject to operation reconciliation; revocation does not undo them. Individually
revoking an issuer does not implicitly revoke other tokens: the listing retains
issuer lineage, and an explicit revoke-with-descendants action closes the whole
issuance subtree. Issuance and subtree revocation serialize to prevent a child
escaping that action. Tokens otherwise remain valid until explicitly revoked;
local bootstrap recovery can revoke all tokens and rotate the bootstrap secret.

### Origin and resource isolation

The WebSocket upgrade checks an exact allowlist of browser origins; wildcards
and `null` origins are rejected. Origin checks supplement token authentication;
non-browser clients can omit or forge Origin and still require a credential.
A local bootstrap connection and ordinary token authentication are distinct.
No ambient cookie authenticates daemon commands. The first application exchange
has a bounded authentication deadline; unauthenticated connections cannot start
streams, subscriptions or expensive work.

Per-connection and global limits cover handshake attempts, message/decompressed
sizes, nesting, token labels, concurrent requests, subscriptions and stream
memory. Limits apply before allocation or side effects and remain in force for
authenticated clients. Bulk streams yield to control and terminal input;
slow clients cannot backpressure a session indefinitely. Protocol tables specify
the wire limits and overflow errors; host adapters enforce process, memory and
file-descriptor budgets with visible admission failures.

## Lifecycle and persistence

A daemon runs until explicitly stopped, even with no sessions or clients.
Manual and on-demand startup are supported. Automatic startup is opt-in.
Process supervision or deliberate detachment separates it from the launching
UI, SSH channel or exec helper. Explicit stop presents affected sessions and
ends only the confirmed scope; new sessions require renewed confirmation.
Panel close and detach do not imply process termination.

| Event | Result |
| --- | --- |
| UI close/crash, network loss, helper exit | Daemon and sessions continue; local recovery survives independently of the connection |
| Host sleep / wake | No progress is promised during suspension; wake invalidates stale connections/control and reconciles state before interaction |
| Daemon crash | Live-process continuity is not guaranteed; persisted workspace identity/metadata survives, but sessions are marked lost/unknown rather than falsely running |
| Process restart | Creates a new session/process identity; never presented as reattachment |
| Agent conversation resume | Explicit tool-specific launch using that tool's resume support; does not restore the old PTY |
| Host reboot / container shutdown | Live processes end; persisted state survives only if its backing storage survives |
| Sign-out | Survival is a configured, platform-tested deployment feature, not a property of being rootless |
| Upgrade | No silent stop/replacement of active work; incompatibility is visible and the running version remains available until explicit retirement |

One daemon at a time owns a workspace's mutable store. Binaries may be installed
side by side, but an upgrade does not start two writers for the same workspace.
Retirement rejects new work while sessions and accepted operations drain; it
can then close viewers and exit. A normal empty daemon does not idle out.
A replacement acquires the workspace lock after the retired process exits.
There is no separate terminal holder promising daemon-crash survival.

### Native platform responsibilities

| Environment | Process and service boundary |
| --- | --- |
| Linux | PTYs and owned process groups; optional user service under systemd where available. Sign-out survival needs deployment configuration such as lingering, verified on the host; otherwise use a manual detached launcher with its stated limits |
| macOS | Native PTYs/process groups; optional launchd user agent. A user agent is tied to the login session; unattended sign-out survival needs a separately configured service running as the intended user |
| Windows | ConPTY and native process handles/job containment; do not attach daemon lifetime to the UI's kill-on-close job. Optional user-context service/task deployment; validate sign-out behavior and required installation permissions |
| Container | PTYs/process containment inside the container; an independent daemon launcher/supervisor, not the exec helper. Mount durable state explicitly; container stop bounds all process guarantees |

[systemd lingering](https://www.freedesktop.org/software/systemd/man/latest/loginctl.html)
controls user-manager survival. Apple's
[launchd documentation](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html)
distinguishes user agents from system services. Windows provides
[ConPTY](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session)
for terminal hosting. These mechanisms support the design; none is evidence of
Scryne's platform acceptance. Filesystem adapters also own case sensitivity,
non-UTF-8 names, symlinks/reparse points, metadata preservation and watcher loss.

## Terminal control and reattachment

The daemon owns the PTY, canonical terminal model, dimensions and output
sequence. Clients render locally. Attach returns a complete checkpoint followed
by ordered output; a tail of arbitrary bytes is not a terminal reconstruction.
Checkpoint replacement is atomic at the client: partial or interrupted data is
never committed as a complete screen. Missing history requests a fresh
checkpoint with an explicit history gap. Unsupported terminal features are
reported as capability limitations, not silently promised fidelity.

| Action | Control result |
| --- | --- |
| Deliberate input to a free terminal | Atomically acquire control and admit the input; first accepted request wins |
| Input while another instance holds control | Refuse without sending bytes to the PTY; present explicit Take control |
| Explicit Take control | Atomically replace the holder and increment the control generation; previous holder's later input/resizes are stale |
| Input by current holder | Extend expiry to five seconds after last accepted nonempty input |
| View, attach, heartbeat or resize | Do not acquire or extend ownership |
| Holder disconnect, detach, credential revocation or lease expiry | Release ownership; loss detection handles silent disconnects |
| No connected interactive clients | All terminals are free immediately when disconnection is known; CLI viewers/controllers follow the same rule as UIs |

The daemon serializes expiry, acquisition, takeover and input admission using
its monotonic clock. At or after the deadline the old generation is expired.
A fresh deliberate input may conditionally acquire a now-free terminal; a stale
message cannot claim a new generation implicitly. Take control with no following
input gets at most five seconds too. Input accepted before takeover may already
be delivered; takeover does not undo it. Queued, unaccepted old-generation input
is rejected with a visible outcome. Resizing requires current ownership; a
viewer fits the existing dimensions locally. Acquisition may supply the
controller's dimensions atomically.

The client sends deliberate input only after authentication, synchronization and
a complete terminal checkpoint. It bounds any locally held, definitely-unsent
input and reports when it cannot be delivered. Reconnect never restores control
by installation ID, silently takes over, or replays uncertain input. A lost input
acknowledgment produces an uncertainty indication, since PTY delivery is not
proof of command execution. The next deliberate input can acquire a free lease.

```mermaid
sequenceDiagram
    participant C as Client
    participant D as scryned
    participant P as PTY and agent
    C->>D: Authenticate and attach session
    D-->>C: Complete checkpoint at output N, then N+1 onward
    C->>D: Deliberate input, conditionally acquire free control
    D->>P: Accepted input under control generation G
    P-->>D: Output
    Note over C,D: Client disconnects; control released when detected
    P-->>D: Output continues into bounded terminal state
    C->>D: Reconnect, synchronize and attach same session
    D-->>C: Retained continuation or replacement checkpoint
    Note over C: Viewer until deliberate acquisition; uncertain input not replayed
```

Exit status and unresolved attention remain discoverable until acknowledged or
explicitly removed. Final screen/scrollback lasts at most 24 hours, within a
1 GiB workspace disk budget; oldest exited histories are evicted first. Eviction
or failed persistence leaves a visible history-unavailable marker without
clearing status or attention. Acknowledgment can release resolved exit metadata;
it cannot clear a newer attention revision. Live terminal state and input have
separate finite protocol budgets; no unlimited transcript is recorded.

## File identity, hashes and conditional I/O

Saved files are authoritative in the daemon environment. Clients hold downloaded
content for responsive editing, not a synchronized checkout. A file reference
includes workspace identity, daemon-issued file identity and its workspace
location. The daemon interprets paths using native semantics. A content hash is
not file identity: replacements, equal-content copies and different workspaces
remain distinct. Daemon-mediated replacement during Save preserves logical file
identity while rebinding its native file handle; an external replacement does
not inherit identity merely by occupying that path. Identity that cannot be
proved after an unobserved rename or restart is reported as uncertain, not
inferred from matching bytes.

A revision binds file identity, observed metadata and content version. The digest
is SHA-256 over exact file bytes, including BOM, original line endings and final
newline, before decoding or normalization. Clients hash encoded save bytes by
the same rule. Text editing preserves the source encoding/format unless changed
explicitly; unsupported encodings and binary formats remain preview/export
resources rather than silently lossy text.

Hash/read results bind to a revision and length. The daemon opens a file, checks
identity and metadata around the read, hashes the returned bytes and rechecks
before publishing the result. Detected mutation aborts the result as unstable;
a bounded retry is allowed, never an endless read loop. Ranges are conditional
on the same revision and cannot be assembled across changed revisions. Watchers
invalidate cached observations; a watcher or remembered mtime is not sufficient
evidence at save or reconnect.

Filesystem APIs cannot promise a coherent snapshot against every non-cooperating
writer that modifies bytes in place. An undetected racing write may produce a
mixed read; the result's hash still describes exactly the bytes returned.
Where an adapter offers stronger snapshot guarantees, it advertises them.
Clients preserve recovery bases and report detected instability rather than
claiming universal atomic compare-and-swap.

### Hash-first reconnect and concurrent editing

The shared core retains base bytes/hash/revision, local draft and generation,
and any fetched remote bytes/revision. Each client has its own draft. On
reconnect it resolves identity and asks for the current hash before fetching
content or computing a diff. Offline edits are never uploaded automatically.

| Reconciliation | Client behavior |
| --- | --- |
| Same identity and equal base/current hash | Reuse retained base bytes without download or diff; update the observed revision binding, preserve local edits, still condition Save on that revision |
| Equal hash but bytes were evicted | Fetch bytes if display/edit needs them; a digest cannot reconstruct content |
| Changed hash, preview | Conditionally fetch current bytes and automatically reload in preview mode |
| Changed hash, edit-mode file | Fetch remote bytes conditionally; compare base/local/remote and offer merge preview, leaving draft and mode unchanged |
| Current hash matches local draft after an agent or another UI writes | Keep edit mode and protected draft/base; matching hashes alone do not establish a completed save or authorize recovery release |
| Delete | Preserve available preview bytes or dirty draft/base; show Deleted on host with Close and Save and restore; restoration uses create-if-absent |
| Rename with proven identity | Update location and relative-resource base, retain draft; if mapping is uncertain, ask the user to choose a target |
| Replacement at the same path | Show identity change even when hashes match; retain draft and require explicit target reconciliation |
| Access failure / unstable read | Preserve local content and show unvalidated/unavailable state; do not reinterpret failure as empty content |

Apply merge is explicit and undoable, including when changes do not overlap.
Overlaps require resolution. A merge preview is bound to the local generation
and remote revision; new typing or remote changes invalidate its application.
Accepted merge establishes the fetched remote version as the new save base;
Save still uses a fresh revision check. The undo operation preserves the base
association needed to interpret the restored draft.

```mermaid
sequenceDiagram
    participant C as Client editor and recovery store
    participant D as Daemon file service
    participant F as Workspace filesystem
    C->>D: Read file, hash and revision R1
    D-->>C: Base bytes B and identity
    Note over C: Edit L locally; checkpoint draft and B
    Note over F: Agent or another UI changes saved bytes
    C->>D: Reconnect: resolve identity and compare hash(B)
    D-->>C: Current hash differs, revision R2
    C->>D: Conditional read at R2
    D-->>C: Remote bytes R, or revision changed
    Note over C: Preview merge B/L/R; explicit undoable Apply merge
    C->>D: Explicit Save, expected R2, operation identity
    D->>F: Recheck then replace under daemon write serialization
    D-->>C: Completed save/revision, conflict, failure or uncertain outcome
    Note over C: Keep recovery until a conclusive outcome
```

### Deleted files

A confirmed deletion from a watch, read/save response or reconnect reconciliation
marks every open view of the file **Deleted on host**. The file stays open with
its available content; deletion never empties the buffer or silently closes it.
A disconnected client cannot infer deletion and continues to label its content
unvalidated until it can reconcile. Permission failures and unstable reads are
not evidence that the file was deleted.

| File state when deletion is confirmed | Available actions |
| --- | --- |
| Preview with complete retained bytes | Close, or Save and restore using those exact bytes |
| Edit-mode file, including after undo or matching external changes | Close, or Save and restore using the current draft; preserve the merge base and undo state |
| Preview with missing or partial bytes | Close; show why Save and restore is unavailable until a complete copy is supplied, rather than restoring an empty or truncated file |

Save and restore is an explicit create-if-absent operation at the original
workspace location. It never overwrites a file that appeared there meanwhile;
a competing creation returns a conflict and retains local content for comparison.
The daemon uses atomic no-replace creation/publication, not a separate existence
check followed by unconditional replacement; unsupported storage reports failure.
A missing parent directory, lost permission or unavailable host is a visible
failure, not permission to choose another target silently. Failed or uncertain
restoration keeps the file open and recoverable. Confirmed restoration binds the
new file identity/revision and returns to preview mode if no newer local edits
remain; newer edits stay in edit mode. The client reconciles uncertain operations
before any retry, using the same rules as other saves.

Close on a deleted preview explicitly abandons its restoration copy when its
last view closes. Close on an edit-mode file retains the Save/Discard/Cancel prompt:
Save performs Save and restore; Discard closes without recreating the file;
Cancel keeps it open. Closing one shared view never discards content still used
by another. UI shutdown/crash is not the explicit Close or Discard action.

While the deletion choice is unresolved, available restoration bytes are held in
the protected recovery store, charged to its finite budget, rather than left to
preview-cache eviction. This is a deletion-recovery record, not a permanent edit
mode for a saved file. Preserve it across UI shutdown/crash until explicit close,
discard or confirmed restoration releases it. Admission/write failures are
visible and retain available bytes in memory with an export option; already
missing bytes cannot be recovered by pinning a cache entry. A replacement at the
same path requires identity reconciliation even when its content matches.

### Saves and uncertain outcomes

Daemon-originated writes serialize per target. Before a save, the daemon checks
identity and expected revision against a fresh read, stages the new content,
preserves supported permissions/metadata and replaces only the intended target.
Platform failures (including sharing violations) are explicit. A detected change
returns conflict without intentionally overwriting it. Temporary-file replacement
can make the write atomic for readers, but cannot close the final check/replace
race against direct external writers. Preserve the checked preimage and submitted
content in bounded operation recovery until the result is reconciled; reject
new saves if that retention cannot be admitted. Post-write checks report detected
interference. The design does not promise recovery of an external version that
was overwritten in that undetectable race.

The client durably records save operation identity, target, expected revision and
submitted content before transmission. A lost response retains the draft and
queries the operation after reconnect. A known successful save updates the base;
subsequent remote changes are reconciled separately. A known conflict or failure
retains recovery. If the outcome record expired or was lost, compare identity,
revision and hashes and offer reconciliation; matching bytes alone do not prove
that this operation succeeded. Never blindly repeat a save with a new operation
ID. Exact deduplication and outcome-retention limits belong to the wire contract.

New typing during a save is not marked saved by an older response. The submitted
generation becomes the confirmed base while newer local edits remain dirty.
Closing after Save requires confirmed success for the current draft generation.

## Editor mode and local recovery

A retrieved file starts in preview mode. Its first local change enters edit
mode and protects its merge base before disposable-cache references are released.
A confirmed Save of the current draft returns it to preview mode without closing
it. Undoing every change back to the saved base leaves the file in edit mode
until explicit Save. The same applies when an agent or another UI writes
identical content: a matching hash does not return the file to preview, discard
its recovery record or resolve a pending save. Edit mode records a local editing
session awaiting explicit Save or close/discard, not necessarily a nonempty diff.
An unresolved deletion retains its separate recovery record and restore actions.
Several views in one client share the document, mode, buffer and recovery ownership.

Hash equality remains a transfer/diff optimization, not proof of identity,
byte-for-byte equality or successful Save. Even an exact local byte comparison
after undo does not change mode automatically. Explicit Save performs the normal
identity/revision checks and writes the intended bytes, or the daemon confirms
byte-for-byte equality at the checked revision before completing a no-op save.
A hash match alone cannot complete that no-op. An unknown earlier save outcome
still needs reconciliation; a new equality observation does not resolve it.

Failed, conflicting or uncertain saves keep an edited draft protected in edit mode.
A save response for an older draft generation never clears newer edits. Returning
to preview releases ordinary draft/base recovery data only after the confirmed
saved bytes are available to preview caching and the recovery-state transition
is committed. Existing in-memory undo can remain available; undo that changes
saved content creates a new draft and protects its base again.

| User action | State and recovery result |
| --- | --- |
| Save without closing | Explicit conditional workspace write; confirmed save of the current draft returns to preview and releases ordinary draft/base recovery data |
| Close edit-mode file | Offer Save, Discard and Cancel to resolve the editing session; warn about discarding unsaved changes when present |
| Save and close | Close only after confirmed save of the current draft; conflict, failure, uncertainty or newer typing keeps it open and recoverable |
| Discard and close | Explicitly release that draft when no other view uses it; return only validated saved bytes to preview caching, never discarded bytes |
| Cancel close | Keep file, buffer and recovery data open |
| Close preview | No unsaved-change warning; last view starts the idle TTL, or explicitly releases an unresolved deletion-restoration copy |
| Close one of several views | Remove that view only; do not discard shared edits or recovery needed by another view |
| UI shutdown or crash | Preserve edit-mode snapshots and bases, even with no net differences, plus pending saves and deletion-recovery records; saved previews follow disposable-cache restoration rules |

A shared-view close that leaves the document open does not act as Discard for
the remaining views. An explicit file-level close addresses all its views and
uses the table's Save/Discard/Cancel rules.

The core checkpoints local recovery atomically at least every two seconds while
changes continue, not a debounce that postpones forever during typing. A missed
commit deadline is a visible recovery failure, including when storage is slow.
It also checkpoints mode/identity transitions and attempts a final flush during
orderly shutdown. Each record contains workspace/file identity, location,
encoding, base bytes/hash/revision, current draft and generation, edited mode,
and pending save/merge or deletion-recovery metadata. Edit-mode snapshots remain
protected even after undo removes every difference or an external writer matches
the draft. Only confirmed Save or explicit close/discard releases that editing
session's recovery data. Saved previews have no ordinary draft recovery record.
Undo is client-owned; the contract preserves unsaved text and merge bases across
restart, not an unlimited persistent undo history.

Recovery records use a separate 1 GiB per-installation budget, with no TTL and
no silent eviction. Quota admission includes base, draft, pending-save and
deletion-restoration bytes, plus atomic-write temporary space. Exceeding capacity
or failing a write leaves the last committed checkpoint intact, keeps current
text in memory, shows that recovery is impaired and offers Save/export/free-space
actions. No other draft
is deleted to satisfy the quota. A crash may lose edits since the last successful
checkpoint; a reported storage failure invalidates the two-second recovery bound.

Browser clients request durable storage, report whether it was granted, and
offer export when it is unavailable or writes fail. Browser persistence is
subject to the platform's
[storage permission and quota model](https://storage.spec.whatwg.org/#persistence).
A suspended browser cannot guarantee timer execution; restoration exposes the
last successful checkpoint time. Recovery and tokens reside only in the trusted
application origin, with separately managed lifecycles.

```mermaid
sequenceDiagram
    participant U as UI and client core
    participant R as Local recovery and cache store
    participant D as Daemon
    U->>R: Commit draft/base, pending save identity or deletion-recovery record
    Note over U: UI closes or crashes; daemon continues
    U->>R: Next launch: restore committed recovery records
    R-->>U: Last checkpoint, mode and recovery-write status
    U->>R: Expire idle previews before restoring preview views
    alt Workspace reachable
        U->>D: Authenticate, query pending save, resolve identity and hash
        D-->>U: Known outcome/current revision, or uncertainty
        Note over U: Reuse equal bytes or fetch/merge; never automatic Save
    else Offline
        Note over U: Restore edited text; label cached previews unvalidated
        Note over U: Expired preview bytes remain unavailable
    end
```

Drafts remain on their originating client. Device handoff requires an explicit
Save or export; another device reads the workspace's current saved revision.
Local autosave is never a workspace save. Clearing a disposable cache does not
clear drafts, edited-mode records or pending save outcomes.

## Preview caches and live refresh

The client cache stores exact saved bytes under workspace, file identity and
revision/hash, with location references separate from blobs. It is disposable
and distinct from protected recovery. The following are finite design defaults;
lower device quotas are allowed and visible. User configuration can raise limits
to finite values; it cannot make untrusted rendering or storage unbounded.

| Resource | Default limit | Exhaustion behavior |
| --- | --- | --- |
| Closed preview idle TTL | 30 minutes since last open view releases it | Expire bytes; retain navigation location |
| Disposable disk bytes | 512 MiB per client installation, including embedded resources and ranged chunks | Evict least-recently-used idle blobs first; bypass disk caching if active content occupies the budget |
| Active encoded content | 128 MiB per client across views, resources and transfers | Cancel/pause background fetches; show a load-limit state rather than allocate without bound |
| Decoded/rendered content | 256 MiB per client; 64 MiB per decoded image | Unload hidden render state or show resource-limit fallback |
| Full text/HTML document | 16 MiB | Use bounded range/source viewing or export; no full renderer/editor admission without an explicit finite limit increase |
| Resource fetches | 8 concurrent per client; 4 MiB maximum in-flight chunk each | Queue with cancellation and reserve within active-byte budget |
| History | 200 locations per view | Drop oldest navigation entry, not an edited document |
| Crash accounting heartbeat | At most 2 seconds between durable active-reference updates while running | Expire conservatively on uncertain accounting |

Idle TTL suspends while any view actively references that resource. Navigating
away, closing the last view and orderly UI shutdown write an idle timestamp.
A hidden but open view can retain a reference; active references do not exempt
it from memory/disk quotas. When quotas require unloading, the UI shows that
content needs reloading. Resources are reference-counted across all live views:
a shared image starts its own idle TTL only when its last reference is released.
An idle document's cached dependency list does not pin its assets. Large media
uses bounded range chunks and cancels prefetch when no view needs it.

The cache journal persists idle timestamps and active-reference heartbeats.
After a crash, references belonging to the dead client run are treated as
released at its last durable heartbeat, never at restoration time. Independent
live client runs retain their own references. A liveness record expires after
ten seconds without a heartbeat; a paused run must reacquire and revalidate
references before using them again. A remembered tab alone keeps nothing live.
Across restart, wall-clock rollback, corrupt timestamps or uncertain elapsed
time expire disposable bytes
conservatively; monotonic clocks govern active-run elapsed time. Recovery drafts
are unaffected. Session restoration never pins previews while the UI is absent.

On reopen, apply expiry/quota eviction first, then validate identity and current
hash. Matching retained bytes avoid another download, including back/forward
through large documents; changed or missing bytes require a conditional fetch.
Back/forward stores locations, fragments and view positions independently of
cache bytes. Navigation within the workspace uses the same validation path as
opening a file directly, and returning cannot restore an expired byte snapshot
as current content.

Offline retained previews are labeled unvalidated with their last validation
time. Expired/evicted bytes are unavailable offline, rather than replaced with
empty content. Missing embedded resources have individual placeholders.
A preview of a previously edited and saved file follows these same cache rules.
Only an unresolved deletion-restoration copy has separate recovery protection;
it too is unvalidated offline and rechecked on reconnect.

Connected previews subscribe to invalidation and refresh automatically.
Every fetch captures identity, revision and the local document generation.
Before publishing, the core verifies these still match and that the file has
not entered edit mode, even if subsequent undo left its bytes unchanged. Editing during a fetch protects the existing base and draft;
the result becomes a remote comparison candidate, not a replacement buffer.
Late navigation/render results cannot paint into another document. Dropped
watch events, reconnect and wake all trigger hash-first reconciliation.

## Linked documents, HTML and Mermaid

Markdown links and embedded images resolve relative to the source document's
workspace location, never its local cache filename. Fragments navigate within a
document; workspace links open the target and enter navigation history. A
project's configured folders form the read scope; a standalone file uses its
explicitly opened directory. Parent traversal outside that scope, absolute paths
outside it and cross-workspace references require explicit user navigation.
Encoded traversal, symlink/reparse escapes and races are checked at the daemon's
opened-resource boundary, not just by the UI's string normalization.

The trusted client broker fetches scoped resources through daemon file services.
Renderers receive only bytes or opaque, expiring resource handles, not tokens,
workspace-wide file access, raw filesystem URLs or command RPC. The daemon
validates each scoped resolution. These restrictions protect against content
acting through the renderer; a fully authenticated malicious client already has
the daemon user's authority.

| Preview content | Supported behavior and isolation |
| --- | --- |
| Markdown | Client-rendered text, links, code and images; raw HTML sanitized to passive elements with no scripts, event handlers, forms or privileged URLs |
| Standalone workspace HTML | HTML/CSS, local images/media and scripts in a sandboxed, credential-free renderer with scoped broker reads; no host application bridge, top-level navigation, popups, forms or automatic external network access |
| External HTTP(S) links | Explicit user action opens the system browser; no daemon credential or workspace resource handle accompanies it |
| External embedded resources / CDN code | Blocked with visible placeholders; no automatic network fetch from document content |
| Other URL schemes | Rejected as active content; launching an external application requires a separate explicit user command |
| External application | Opens an exported/local copy; writes to that copy are not a remote save and cannot silently overwrite the workspace |

A native client can serve resources through its isolated local renderer broker;
a browser can use an isolated sandbox and message broker. Neither requires a
second daemon HTTP file server. Broker handles are bound to the preview scope
and expire on closure; HTTP caches and service workers cannot retain hidden
copies outside the cache budgets/TTL. Document scripts cannot register service
workers or access trusted-origin cookies/storage. Renderers share the active
memory budgets; an unresponsive HTML renderer is terminated after five seconds
without a host-watchdog response and replaced by a visible retry/source fallback,
without losing editor recovery. A client that cannot isolate and terminate
script execution supports passive HTML only and explains that scripts are
disabled; a sandbox attribute alone is not an execution-resource boundary.

Remote development servers have their own origins and protocols, including hot
reload; they require an explicitly configured route/tunnel, not file-cache
rewriting. A workspace host's `localhost` is never interpreted as the client's.
Browser tab placement, design-mode inspection and port discovery are client or
future service extensions; they grant no preview-to-command bridge implicitly.

Mermaid fenced blocks render on the client. The supported baseline is flowchart,
sequence, class, state, entity-relationship, Gantt and pie syntax. Clients publish
their bundled renderer version and supported families. Unknown syntax/families
show source and an error; source remains editable. Document changes invalidate
and rerender the affected diagrams with the same generation checks as previews.

| Mermaid limit | Default and fallback |
| --- | --- |
| Input per diagram | 64 KiB UTF-8; larger blocks show source and a limit message |
| Graph size | 500 nodes / 1,000 edges where applicable; enforce during parsing before layout |
| Render execution | 2 seconds per diagram in a cancellable isolated worker/process; at most 2 concurrent renders |
| Result size | 4 MiB sanitized output per diagram, charged to active render budget |
| Content policy | Strict security mode, no clickable callbacks, HTML labels, includes or remote resource loads; document directives cannot weaken policy |

[Mermaid's configuration](https://mermaid.js.org/config/schema-docs/config.html)
provides security and size controls; the client additionally enforces the stated
execution and output budgets outside the renderer. Invalid, oversized or timed-out
diagrams visibly fall back to source. Rendered SVG is sanitized and isolated
like other preview content, without daemon credentials or command access.
