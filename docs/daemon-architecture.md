# Scryne UI and daemon architecture

## Current design scope

This is the target architecture for
[012-scryned-design](../specs/012-scryned-design-spec.md), revised for the
[second opinion](../specs/012-scryned-design-second-opinion.md). It describes
service boundaries and product behavior, not a claim that the runtime implements
them. The [protocol](scryned-protocol.md) defines the daemon's methods and
limits; [client editing](client-editing.md) defines the editor and preview
policy that clients implement above it. `scry` exercises daemon services before
a desktop client is built on them; an independent second-language light client exercises
the same contract without Rust internals. UI framework selection, container
provisioning and a replacement agent harness are outside this design.

## Protocol compatibility

This section describes the accepted post-013 target. See the
[target protocol draft](scryned-protocol-next.md) for the changed handshake and
resize contract; the [implemented reference](scryned-protocol.md) and 013 runtime
retain their current behavior until a coordinated implementation cycle.

Each client and daemon implements one protocol version, and both major and minor
must match exactly. There is no application capability negotiation or backward
compatibility. Protocol changes ship as coordinated updates to `scry`, the Scryne
UI and `scryned`. On mismatch, report client/server versions and update guidance;
keep client-local configuration, scratches and recovery usable. Product build
versions need not be identical when their protocol versions match. Git is
read-only initially; writes require a future coordinated protocol revision,
not a client-side shell fallback. Terminal rendering support and platform
limitations remain distinct from application protocol compatibility.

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
| Project | Named grouping of roots (folders), files, repositories, terminal sessions and agent sessions in a workspace |
| Root | A registered native directory in the workspace; the unit of listing, watching and repository discovery; may belong to several projects |
| Launch profile | Daemon settings entry naming a shell, command, program or agent, resolved in the daemon environment |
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

### Client profiles

A client is not required to be thin, but a genuinely thin client must be
possible. The daemon owns the terminal emulator, the status machine, projects,
Git observation and file I/O precisely so that a phone, a first browser UI or a
second-language conformance client can be a light client. The contract is the same
for every profile; the profile says how much of it a client implements.

| Profile | Owns locally | Does not need |
| --- | --- | --- |
| Light | Rendering of rows and screens, key/mouse encoding, attention actions, launching by profile, whole-file save of small text with a side-by-side choice on conflict, and a pending-save record of each submitted save until its outcome is known | Drafts kept past Save, recovery store, merge, caches, HTML sandbox, Mermaid |
| Editor | Light plus editor buffers, undo, two-second recovery, hash-first reconnect, merge, deletion restore, project/root/session mutations | Rendering isolation |
| Preview | Editor plus confined read scopes, disposable caches, sanitized Markdown, isolated HTML, Mermaid | — |

## Authority and service boundaries

| Component | Authority and responsibilities |
| --- | --- |
| Daemon | Projects, roots and session membership; launch profiles, launch environment, command typing and agent resume; terminal/agent processes, terminal model/output; status and attention with read/dismissed state; Git observation; search; listings, watches and file I/O |
| Presentation client | Rendering, input, layout, editor buffers/undo, conflict presentation, navigation and preview rendering |
| Shared client core | Connection/synchronization state machines, request outcomes, reattachment, and for editor/preview profiles the cache/recovery policy, revision checks, refresh generations and close transitions |
| Client platform adapter | Network/helper I/O, clocks, credential and recovery storage, render isolation; executes effects requested by the I/O-free core |
| Connection adapter | Opens a verified route and transports the application connection; owns no durable workspace or session |
| Daemon platform adapter | Native PTY/process containment, service lifecycle, filesystem replace/watch behavior and protected state storage |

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

The shared core defines policy independently of any UI framework and OS I/O. A different
client library implements the same documented state machines; each UI does not
invent its own retries, draft eviction or conflict rules. Local workspace work uses the
same daemon services as remote workspace work, including revision-checked saves.
The client's own configuration is an explicit exception: it uses client-local
identity and atomic local storage through the client platform adapter, while
sharing document editing and recovery semantics. It remains available without a
daemon. This exception does not authorize bypassing daemon I/O for workspace files.

Existing agent tools retain their own authentication, configuration and execution
policy. The daemon launches them in their workspace environment and observes
terminal output, hooks and files. It does not orchestrate their conversations.
Launch paths, shell, environment and permissions are resolved at the daemon;
a client's filesystem path is never assumed to exist there.

| Service | Shared state and boundary |
| --- | --- |
| Projects, roots and sessions | Stable IDs and revisioned rows; a session's project is a daemon field changed only by an explicit move; simultaneous changes use expected revisions, not last-arriving overwrite |
| Launch profiles | Daemon settings rows; the daemon resolves them to argv in a captured login-shell environment and types the configured command after the prompt |
| Status and attention | Daemon monitoring continues without a UI; read, dismissed and cleared state is shared, persisted and bound to the observed revision so new attention is not cleared accidentally |
| Git | Read-only in 0.2: discovery, status, diff, log and worktree listing against daemon-side repositories with bounded concurrency and timeouts; writes are a later extension |
| Search | Name index and cancellable text search under roots; results independent of UI lifetime |
| Listings and watches | Paginated snapshots and revisioned subscriptions on files and directories; missing event history requires resynchronization |
| Files and confined reads | One file service for reads, ranges, hashes, resolution and conditional saves; previews get reads confined to a scope of roots through the client broker. The daemon never renders, fetches links or keeps navigation state |
| UI state | Focus, layout, navigation, editor modes, undo and drafts are client-local; they are not shared acknowledgments or workspace metadata |

Disconnected workspace state is visibly stale. Its retained layout and dirty
buffers remain accessible even when live project lists exclude the workspace.
Service requests distinguish accepted work from completed work. Cancellation
and a missing reply do not imply rollback. The wire reference specifies method
schemas, operation retention, pagination, stream accounting and resynchronization.

## Workspace services

The daemon is the ADE. The daemon-owned work a client presents outside the
terminal is the
[workspace service methods](scryned-protocol.md#workspace-services). This
section records the decisions those methods rest on.

| Decision | Resolution |
| --- | --- |
| Projects and roots | A project is a named ordered list of roots and files plus metadata. A root is registered once from a user-picked native directory and may belong to several projects. Nothing is pruned implicitly: a project with no items and no sessions stays until the user removes it; a root whose directory vanished stays visibly stale |
| Session membership | A daemon field. New session shows and allows changing the project; a session's cwd may move anywhere without changing its project; only an explicit move changes it. Removing a project refuses, orphans or ends its sessions as the user chooses, with the confirmed list |
| Launch profiles | Daemon settings, because they name programs that must exist in the daemon environment. The daemon captures a login-shell environment once per start, applies the settings environment and scrub list, expands `~` and variables there, generates the agent conversation ID, types the command after the prompt settles, and decides resume versus restart from the profile and the recorded conversation ID. Presentation fields ride along in the row |
| Attention | The existing status machine is the row value, with a separate unread flag and the mark read / dismiss / clear / dismiss all actions the Inbox needs. It persists across daemon restart. Hooks and `scry report` deliver the same report as the in-band OSC sequence through a method; focus is reported by clients, not inferred |
| Git | Read-only now: discovery with bounded depth and directory budget, porcelain v2 status without optional locks, diff against HEAD/index/worktree/range, log and worktrees. Stage, unstage, revert, commit, worktree creation and removal, merge, fetch and push are deferred to a future coordinated protocol revision, shaped by deriving a project into worktrees on a new branch and finishing it by merging back and removing the derived project; worktree creation is the first write the ADE needs. Delivery policy (commit, push, PR) stays with the developer |
| Search | A daemon name index for Quick open and a cancellable text search job |
| Session restore | Automatic recreation of remembered sessions is gone; a client offers an explicit resume, restart or shell for an exited or lost session |

## Connections and endpoint discovery

[WebSocket](https://www.rfc-editor.org/rfc/rfc6455.html) supplies message framing;
[JSON-RPC 2.0](https://www.jsonrpc.org/specification) supplies envelopes and
correlation. The [application protocol](scryned-protocol.md) defines authentication,
initialization, exact protocol versions, operations, events and binary streams
above them. A route never substitutes a different RPC dialect. Terminal output,
terminal input, checkpoints and file bytes use bounded binary streams multiplexed
on the same connection, never base64 inside JSON text; one connection carries
the text control channel and all binary streams.

| Route | Discovery and connection |
| --- | --- |
| Local native | `scry` or the platform adapter reads the protected endpoint descriptor; starts a missing daemon through the configured launcher and connects to loopback WSS |
| SSH | Verify the SSH host using the user's SSH configuration; tunnel to the target's loopback endpoint or use a byte bridge to that endpoint, without allocating a transport PTY |
| Docker / Podman | Explicitly select an existing container and daemon OS user; one `exec` at login reads the endpoint descriptor and mints a token. Traffic then uses the container's published WSS port when the profile names one, otherwise an exec helper bridges to the endpoint inside the container. No transport PTY and no SSH |
| Private network / Tailscale | Explicit WSS URL with verified TLS and daemon token; a listener's daemon settings name a browser-trusted certificate and key, such as `tailscale cert` issues; network access policy is an additional boundary, not enrollment |
| Browser | Connect directly to an allowed WSS endpoint with browser-trusted TLS; a same-machine browser needs a locally trusted certificate; SSH/container access needs a native route implementation or a deliberately configured local helper |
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
container access does not remove daemon authentication. A Unix socket or named
pipe for the local route is an optional implementation simplification carrying
the same messages and tokens.

Byte bridges carry the same TLS/WebSocket connection. A browser-facing helper
that terminates a connection exposes a protected loopback WSS endpoint, checks
origins and authenticates its client, and verifies the onward endpoint. It
forwards the same application messages, owns no durable sessions, and exposes
no general command proxy. Provisioning a route/helper is explicit. Failure of a
helper disconnects clients and cancels its transient transfers, not terminals.
No connection helper or client silently installs or replaces a running daemon.

## Security and credentials

Authenticated clients have the daemon user's authority, including issuing
credentials, running tools and accessing that user's files. No token is
narrower. There is no multi-user role system. The threat
model covers other local users, unintended network clients, malicious preview
content, malformed input and resource exhaustion. Arbitrary execution already
held as the daemon's OS user, a hostile administrator and compromise of a
trusted client application are outside it.

### Protected daemon state and the first token

Daemon settings and state use a `scryned` namespace, separate from the Scryne
client's `scryne` settings, layout, caches and recovery. The daemon owns its
workspace metadata, credential verifiers and TLS key; each client owns its
connection profiles and issued bearer tokens. The
[protocol's path contract](scryned-protocol.md#routes-and-trust) defines platform
locations and `SCRYNED_*` overrides. Discovery metadata resides in the daemon's
protected state runtime directory; client settings overrides do not redirect it.

There is one authentication path. The daemon binary itself mints the first
token: `scryned token new --label <text>` writes a root credential into the
protected store and prints the secret once. The developer pastes it into
`scry login` or a client's connection profile; from then on that client issues
and revokes further tokens over the connection like any other. The command does
not need a running daemon, and a running daemon reloads the store when it
changes and before refusing an unknown token. `scryned token revoke --all` is
the recovery path when every token is lost. No bootstrap secret, loopback
exception or separate IPC exists.

| Platform | Durable state protection |
| --- | --- |
| Linux / macOS | User-owned directory mode 0700; store/key files mode 0600; owner checks and exclusive creation; reject symlink traversal and unsafe parent directories |
| Native Windows | User-owned application state directory with a protected DACL granting the daemon user's SID access, without inherited grants to other ordinary users; validate owner/ACL and reject reparse-point redirection |
| Container / WSL | Apply the native rules inside that environment; map the intended user explicitly and do not expose the store through shared/public mounts |

Protection is checked through opened handles, including parent ownership and
replacement, rather than a check followed by an unchecked reopen. If the
filesystem cannot enforce the required protection, the daemon fails closed.
Windows files support explicit
[access controls](https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights).
The TLS private key and descriptor receive the same directory protection; the
daemon generates its key and self-signed certificate at first start and rotates
them only on an explicit command, after which pinned clients repair trust.
Loopback reachability, a claimed username or a workspace ID grants no authority.

### Issuance, storage and revocation

The token command and authenticated clients can issue labeled 256-bit random
bearer tokens. Every token is independent and has the same authority. The
daemon stores a verifier, token ID, label and creation time, not recoverable
token secrets. The
issuance result reveals the secret once; listing never does. Labels are
descriptive, not unique security identifiers. Delivery uses the authenticated
connection and explicit copy/export or a protected file. Tokens never enter
URLs, command-line arguments, ordinary logs, preview resources or diagnostic
dumps. Lost issuance responses are recovered by revoking the identified issuance
and issuing a replacement, not listing secrets.

Native clients store tokens in OS credential storage, falling back only to
explicitly protected same-user files. A browser keeps a token in memory unless
the user chooses persistent storage in the trusted application origin; preview
origins never share it. Browser storage does not defend against script execution
in that trusted origin. Clearing/revoking credentials does not discard drafts.

Revocation is durable, denies new authentication, closes active connections for
that token and releases their terminal control. Accepted side effects remain
subject to operation reconciliation; revocation does not undo them. Revoking a
token never revokes another one; one token per device keeps revocation precise.
Tokens otherwise remain valid until explicitly revoked.

### Origin and resource isolation

The WebSocket upgrade checks an exact allowlist of browser origins; wildcards
and `null` origins are rejected. Origin checks supplement token authentication;
non-browser clients can omit or forge Origin and still require a credential.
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
| Upgrade | No silent stop/replacement of active work; incompatibility is visible and the running version remains available until explicit retirement. Retirement drains until every session ends, so upgrading ends all live agent sessions; the replacement reattaches nothing |

One daemon at a time owns a workspace's mutable store. Binaries may be installed
side by side, but an upgrade does not start two writers for the same workspace.
Retirement rejects new work while sessions and accepted operations drain; it
can then close viewers and exit. A normal empty daemon does not idle out.
A replacement acquires the workspace lock after the retired process exits.
There is no separate terminal holder promising daemon-crash survival. Handing
PTY and listener descriptors to a replacement process (`SCM_RIGHTS` on Unix) is
a possible future extension that Windows cannot offer; it is not part of 0.2.

### Native platform responsibilities

| Environment | Process and service boundary |
| --- | --- |
| Linux | PTYs and owned process groups; optional user service under systemd where available. Sign-out survival needs deployment configuration such as lingering, verified on the host; otherwise use a manual detached launcher with its stated limits |
| macOS | Native PTYs/process groups; optional launchd user agent. A user agent is tied to the login session; unattended sign-out survival needs a separately configured service running as the intended user |
| Windows | ConPTY and native process handles/job containment; do not attach daemon lifetime to the UI's kill-on-close job. Optional per-user Task Scheduler task at logon running `scryned start` in the user's session (a Windows service would run in session 0, where ConPTY terminals are not the user's), or an `HKCU` `Run` value when the task needs administrator rights; neither restarts a failed daemon nor survives sign-out |
| Container | PTYs/process containment inside the container; an independent daemon launcher/supervisor, not the exec helper. Mount durable state explicitly; container stop bounds all process guarantees |

[systemd lingering](https://www.freedesktop.org/software/systemd/man/latest/loginctl.html)
controls user-manager survival. Apple's
[launchd documentation](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html)
distinguishes user agents from system services. Windows provides
[ConPTY](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session)
for terminal hosting. These mechanisms support the design; none is evidence of
Scryne's platform acceptance. Filesystem adapters also own case sensitivity,
non-UTF-8 names, symlinks/reparse points, metadata preservation and watcher loss.
A service-started daemon has no login environment of its own; it captures one
from the user's login shell at start so launched agents inherit `PATH`, agent
sockets and locale.

## Terminal control and reattachment

The daemon owns the PTY, canonical terminal model, dimensions and output
sequence. Clients render locally. Attach returns a complete checkpoint followed
by ordered output; a tail of arbitrary bytes is not a terminal reconstruction.
The checkpoint encodes rows as attribute runs, so an ordinary screen is tens of
kilobytes and scrollback beyond the most recent rows is paged on demand rather
than shipped with every checkpoint. Checkpoint replacement is atomic at the
client: partial or interrupted data is never committed as a complete screen.
Missing history requests a fresh checkpoint with an explicit history gap.
Unsupported terminal features are reported as capability limitations, not
silently promised fidelity. The daemon answers colour and size queries itself,
since it owns the palette.

Input is a per-attachment binary stream: one frame per key or paste chunk,
no encoding and no request round trip. The stream's credit is flow control only
and returns whether a frame was written or refused. Separate delivered and
refused events report every byte's outcome exactly once. Control is decided per
frame on the daemon's clock:

| Action | Control result |
| --- | --- |
| Input frame to a free terminal | Atomically acquire control for that connection and write the bytes; first admitted frame wins |
| Input frame while another connection holds control | Refuse without sending bytes to the PTY; the client presents explicit Take control |
| Explicit Take control | Atomically replace the holder and increment the control generation; the previous holder's in-flight frames and later resizes are stale |
| Input or deliberate resize by current holder | Apply and extend expiry to five seconds after admission |
| Deliberate resize of a free terminal | Atomically acquire control and apply dimensions; never replace another holder |
| View, attach, scrollback or heartbeat | Do not acquire or extend ownership |
| Holder disconnect, detach, credential revocation or lease expiry | Release ownership; loss detection handles silent disconnects |
| Former holder types after its lease expired | Simply acquires again if the terminal is still free; a pause costs a generation, never a prompt |
| No connected interactive clients | All terminals are free immediately when disconnection is known; CLI viewers/controllers follow the same rule as UIs |

The daemon serializes expiry, acquisition, takeover and input admission using
its monotonic clock. At or after the deadline the old generation is expired.
Take control with no following input gets at most five seconds too. Input
accepted before takeover may already be delivered; takeover does not undo it.
Refused frames are certain non-delivery and are shown, not resent. Resizing
acquires free control or uses current ownership, renewing the lease; it never
takes an occupied lease. A viewer anchors the canonical screen at the upper left,
fills spare space with background and scrolls overflow without independent reflow.
Passive size notifications and reconnect do not emit resize requests. Each client
instance shows at most one view per session, even across windows; opening it again
reveals that view. New splits use distinct sessions. Refused resize requests are
not queued for later automatic acquisition.
Acquisition may supply the controller's dimensions atomically through Take
control.

The client sends input only after authentication, synchronization and a
complete terminal checkpoint. It bounds any locally held, definitely-unsent
input and reports when it cannot be delivered. Reconnect never restores control
by installation ID, silently takes over, or replays uncertain input: bytes sent
but reported neither delivered nor refused when a connection dropped are shown
as uncertain, since PTY delivery is not proof of command execution anyway. The next
input or deliberate resize can acquire a free lease.

```mermaid
sequenceDiagram
    participant C as Client
    participant D as scryned
    participant P as PTY and agent
    C->>D: Authenticate and attach session
    D-->>C: Complete checkpoint at output N, then N+1 onward
    C->>D: Input frame on the attachment's input stream
    D->>P: Free terminal acquired; bytes written under generation G
    D-->>C: Bytes reported delivered; credit returned
    P-->>D: Output
    Note over C,D: Client disconnects; control released when detected
    P-->>D: Output continues into bounded terminal state
    C->>D: Reconnect, synchronize and attach same session
    D-->>C: Retained continuation or replacement checkpoint
    Note over C: Viewer until the next input frame; unreported bytes not replayed
```

Exit status and unresolved attention remain discoverable until dismissed or
explicitly removed. Final screen/scrollback lasts at most 24 hours, within a
1 GiB workspace disk budget; oldest exited histories are evicted first. Eviction
or failed persistence leaves a visible history-unavailable marker without
clearing status or attention. Dismissal can release resolved exit metadata;
it cannot clear a newer attention revision. Live terminal state and input have
separate finite protocol budgets; no unlimited transcript is recorded.

## File identity, hashes and conditional I/O

Saved files are authoritative in the daemon environment. Clients hold downloaded
content for responsive editing, not a synchronized checkout. A file is
identified by its workspace location: workspace identity plus root plus native
path components. The daemon interprets paths using native semantics. A content
hash is not identity: equal-content copies at different locations and different
workspaces remain distinct. The native inode or file index is reported with
every observation as advisory continuity. Agents, formatters, `git checkout`
and most editors publish a write by renaming a temporary file into place, which
changes that native identity; the design treats such a replacement exactly like
an in-place change, so the common case of an agent editing an open file is an
automatic Following file refresh or an undoable merge preview for Editing draft, never an identity prompt.
Continuity is used to label watch events and to follow observed renames.

A revision binds location, observed metadata and content version. The digest
is SHA-256 over exact file bytes, including BOM, original line endings and final
newline, before decoding or normalization. Clients hash encoded save bytes by
the same rule. Text editing preserves the source encoding/format unless changed
explicitly; unsupported encodings and binary formats remain preview/export
resources rather than silently lossy text. The daemon classifies content kind,
encoding hint and line endings from a bounded sniff so clients do not route by
extension alone.

Hash/read results bind to a revision and length. The daemon opens the location,
checks metadata around the read, hashes the returned bytes and rechecks before
publishing the result. Detected mutation aborts the result as unstable; a
bounded retry is allowed, never an endless read loop. Ranges are conditional on
the same revision and cannot be assembled across changed revisions. A file read
as ranges is hashed once; later ranges check its recorded metadata, and the
client verifies the assembled digest. Watchers
invalidate cached observations; a watcher or remembered mtime is not sufficient
evidence at save or reconnect.

Filesystem APIs cannot promise a coherent snapshot against every non-cooperating
writer that modifies bytes in place. An undetected racing write may produce a
mixed read; the result's hash still describes exactly the bytes returned.
Where an adapter offers stronger snapshot guarantees, it advertises them.
Clients preserve recovery bases and report detected instability rather than
claiming universal atomic compare-and-swap.

### Hash-first reconnect and concurrent editing

The daemon's part of reconnect is small: a stat with the client's known digest
answers whether retained bytes are current without a download, conditional reads
supply a merge candidate bound to one revision, and watches report changes,
replacements, renames and confirmed deletions as hints. Everything the editor
does with those answers, from reusing equal bytes through the undoable merge to
Save/Discard/Cancel and deletion restoration, is specified in
[client editing](client-editing.md#hash-first-reconnect-and-concurrent-editing).
Offline edits are never uploaded automatically, and no daemon event ever turns
into a save.

### Saves and uncertain outcomes

Daemon-originated writes serialize on the resolved native target, so nested
roots and case aliases of one file share a lock. Before a save, the daemon
checks the expected revision against a fresh read, stages the new content,
preserves supported permissions/metadata and replaces only the intended target.
Replace through a final link updates the link's target when that target is inside
a registered root and refuses otherwise; create never follows a link. Platform failures (including sharing violations) are explicit. A
detected change returns conflict without intentionally overwriting it.
Temporary-file replacement makes the write atomic for readers, but cannot close
the final check/replace race against direct external writers. Preserve the
checked preimage and submitted content in bounded operation recovery until the
result is reconciled; reject new saves if that retention cannot be admitted.
Post-write checks report detected interference. The design does not promise
recovery of an external version that was overwritten in that undetectable race.
Deletion restoration is an atomic create-if-absent at the original location; a
competing recreation conflicts and never overwrites.

The client durably records save operation identity, target, expected revision and
submitted content before transmission; a light client keeps only that record,
and says so when storage refuses it. A lost response retains the draft and
queries the operation after reconnect. A known successful save updates the base;
subsequent remote changes are reconciled separately. A known conflict or failure
retains recovery. If the outcome record expired or was lost, compare revision and
hashes and offer reconciliation; matching bytes alone do not prove that this
operation succeeded. Never blindly repeat a save with a new operation ID. Exact
deduplication and outcome-retention limits belong to the wire contract.

## Client editing, recovery and previews

Editor mode, the two-second local recovery checkpoint and its 1 GiB budget,
merge, deletion restoration, Save/Discard/Cancel, disposable preview caches with
their TTL and quotas, linked-resource scoping, HTML isolation and Mermaid limits
are client policy shared by every editor and preview client. They were part of
this document and now live in [client editing](client-editing.md), so that this
architecture stays weighted toward the daemon that is the ADE. The daemon's
obligations toward them are the conditional reads and saves, watch hints,
preview scopes and retained operation outcomes defined in the protocol.
