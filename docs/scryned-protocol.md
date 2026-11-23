# scryned application protocol

## Status and normative scope

This is the target contract for [spec 012](../specs/012-scryned-design-spec.md)
and the [daemon architecture](daemon-architecture.md). It specifies application
protocol **0.2**, not the currently shipped protocol. It changes no executable
behavior. All clients, including `scry`, use these semantics. No Rust types,
serialization layouts or UI framework behavior are part of this contract.

MUST, MUST NOT, SHOULD and MAY have the meanings in
[RFC 2119](https://www.rfc-editor.org/rfc/rfc2119.html) and
[RFC 8174](https://www.rfc-editor.org/rfc/rfc8174.html) when capitalized.
Unqualified requirements and field tables are normative. Examples illustrate
those rules; their short opaque IDs are valid identifiers, not security secrets.

| Layer | Standard behavior | Scryne-defined behavior |
| --- | --- | --- |
| Transport | [RFC 6455 WebSocket](https://www.rfc-editor.org/rfc/rfc6455.html): upgrade, framing, masking, fragmentation, control frames and close | WSS endpoint, subprotocol, message limits, application heartbeat and stream multiplexing |
| Control | [JSON-RPC 2.0](https://www.jsonrpc.org/specification): request/response/error envelopes, ID correlation, notifications and batch processing | Object parameters, string request IDs, methods, events, operation identities and bounded batches |
| Encoding | [RFC 8259 JSON](https://www.rfc-editor.org/rfc/rfc8259.html) and [RFC 4648 base encodings](https://www.rfc-editor.org/rfc/rfc4648.html) | Duplicate-key rejection, integer restrictions, opaque revisions and base64url path representation |
| Content | [FIPS 180-4 SHA-256](https://csrc.nist.gov/pubs/fips/180-4/upd1/final) | Exact-byte hashing, identity/revision binding and file race handling |
| Browser | [WebSocket API](https://websockets.spec.whatwg.org/) | First-message authentication; no custom-header or WebSocket ping API requirement |

Everything below the standard envelope/framing layer is a Scryne rule; neither
JSON-RPC nor WebSocket supplies persistence, exactly-once effects, terminal
reconstruction or filesystem compare-and-swap.

## Types, identity and evolution

Notation `field: Type` means required; `field?: Type` means optional and absent
unless stated. `T|null` allows explicit null; optional does not imply nullable.
Arrays are ordered. Unknown request fields are rejected with `-32602` to catch
misspelled preconditions. Unknown response/event fields are ignored. Unknown
required enum values or event kinds invalidate that resource's synchronization;
they MUST NOT be treated as a default value. Optional extensions use negotiated
capabilities. All strings are valid Unicode scalar sequences without unpaired
surrogates. Bounds count UTF-8 bytes unless a different unit is stated.

| Type | Encoding and meaning |
| --- | --- |
| `Id` | Nonempty ASCII `[A-Za-z0-9_-]`, at most 128 bytes; opaque, case-sensitive; generated IDs use at least 128 random bits; human-sized IDs in examples are illustrative |
| `U64` | Canonical decimal string `0` or `[1-9][0-9]*`, at most 18446744073709551615; compare numerically, never as floating point |
| `Count` | JSON integer 0..4294967295, further bounded by its field; no exponent/fraction notation |
| `Revision` | `Id`, equality-only; never order or parse it |
| `Digest` | 64 lowercase hex characters, SHA-256; no prefix |
| `Time` | UTC timestamp `YYYY-MM-DDTHH:mm:ss.SSSZ`; informational wall clock, not a lease clock |
| `Version` | `{major: Count, minor: Count}`, each at most 65535 |
| `Size` | `{cols: Count, rows: Count}`, each positive, cols ≤ 2000, rows ≤ 1000, product ≤ 200000 |
| `Meta` | JSON object, at most 4096 encoded bytes, application data without executable meaning |
| `Location` | `{workspaceId: Id, rootId: Id, segments: [Name]}`; root and segments are daemon filesystem coordinates, never a client cache path |
| `Name` | `{encoding: "utf8"\|"unix-bytes"\|"windows-utf16le", value: string}`; utf8 is literal, other values are canonical unpadded base64url of raw bytes/code units |
| `FileRef` | `{workspaceId: Id, fileId: Id, location: Location}` |
| `FileVersion` | `{file: FileRef, revision: Revision, length: U64, sha256: Digest, modifiedAt: Time\|null, mediaType: string, identity: "proven"\|"uncertain", consistency: "checked"\|"snapshot"}` |

A Name is a single native component: reject empty, NUL, separators, `.` and `..`.
Decode before validation; reject wrong-platform raw names and malformed UTF-16
byte lengths. A Windows component cannot use `:`, drive syntax or alternate data
streams. FileRef workspace IDs must agree with the authenticated workspace and its
Location; conflicting identity/location bindings return conflict, never retarget
a write. FileVersion identity uncertain cannot authorize replace until the user
explicitly resolves the intended target through file.locate.
The daemon determines native casing, aliases and normalization, returning
canonical locations without folding Unicode on the client. Roots are registered
native absolute directories (including Windows volumes/UNC roots), not a claim
that the whole host is a single portable tree. Native paths entered by the user
are resolved at the daemon by `file.locate`; their display spelling is not identity.

| Identity | Authority, scope and lifetime |
| --- | --- |
| Workspace | Daemon durable store; independent of route, process, hostname and UI window |
| Incarnation | New random daemon ID at every start; scopes revisions, cursors, streams, subscriptions and attachments |
| Credential | Durable token ID and issuer lineage; authenticates authority, not a client installation |
| Installation / instance | Client-generated persistent installation / one client run; descriptive, cannot reacquire control |
| Connection | Daemon-assigned per successful initialize; never survives transport loss |
| Project / session | Daemon durable IDs; a restarted process gets a new session ID; exit metadata can outlive output |
| File | Daemon logical identity; internal Save preserves it; external replacement does not; uncertain continuity is explicit |
| Request | Client string ID unique for the entire connection; one response, no cross-connection retry meaning |
| Operation | Client-generated ID scoped to workspace; durable admission/outcome and deduplication rules below |
| Subscription / stream / attachment / scope | Daemon-assigned connection-local handles, never reused within that connection |
| Terminal checkpoint / output sequence | Daemon checkpoint ID and monotonically increasing U64 within a session incarnation |

The subprotocol is `scryne.rpc`; application versions are negotiated separately.
Clients send supported versions in preference order. The daemon chooses the
highest common minor at a compatible level: at major zero only identical minors
are compatible; at major ≥ 1 majors must match. This reference offers only 0.2.
No overlap returns `incompatible`; neither side silently replaces a daemon.
Stable-major minors only add opt-in methods/fields/capabilities. Breaking semantics
require a new level. Capability names are versioned strings; required unsupported
capabilities refuse initialization, optional ones use their intersection. Core
0.2 includes operations, synchronization, files, scopes and `terminal.screen-v1`.
Optional `file.snapshot-v1` promises stronger coherent reads. Vendor methods use
`x.<vendor>.<method>` and need a negotiated versioned capability; no `rpc.*` use.

## Discovery, transport and authentication

### Routes and trust

The protected endpoint descriptor is JSON with `workspaceId`, `incarnation`,
`versions: [Version]`, `url` (WSS URL ending `/rpc`) and
`spkiSha256: Digest` (hash of TLS public-key SubjectPublicKeyInfo DER). Default
paths keep daemon-owned files under `scryned`, separate from the Scryne
client's `scryne` directories. The document name `scryned-protocol.md` identifies
the daemon's service contract; every client uses it.

| Platform | Daemon settings file | Daemon state directory |
| --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/scryned/settings.jsonc`, default `~/.config/scryned/settings.jsonc` | `$XDG_STATE_HOME/scryned`, default `~/.local/state/scryned` |
| macOS | `$XDG_CONFIG_HOME/scryned/settings.jsonc`, default `~/.config/scryned/settings.jsonc` | `~/Library/Application Support/scryned` |
| Windows | `%APPDATA%\scryned\settings.jsonc` | `%LOCALAPPDATA%\scryned` |

The descriptor is `<daemon-state>/run/endpoint.json` on every platform. The
runtime directory remains within protected daemon state so discovery can outlive
a login session; it is not placed under `$XDG_RUNTIME_DIR`. Stale descriptors
still require lock/liveness checks and never authorize killing a process.
`SCRYNED_CONFIG` overrides the daemon settings file; `SCRYNED_STATE_DIR` overrides
its state directory; `SCRYNED_RUNTIME_DIR` overrides the descriptor's directory.
Overrides must be absolute, nonempty paths and satisfy the same protection rules.
Unset/empty overrides use defaults; relative overrides are rejected. Ignore
relative XDG base-directory values and use the stated fallback. Clients and
`scry` use these daemon locations for local discovery; client settings overrides
do not redirect daemon storage.

Daemon settings cover listeners, allowed origins, resource limits and host launch
configuration. Its state holds workspace identity, projects, credential verifiers,
bootstrap/TLS secrets, operations and terminal history. Client settings, connection
profiles, layout, preview caches and protected drafts remain client-owned under
`scryne` or the client's own application namespace; client bearer tokens use its
credential store. Neither component rewrites the other's settings. Sharing daemon
discovery metadata does not merge the stores.

Descriptor/secret reads use
opened-handle owner and parent protection checks; Unix directories are 0700,
files 0600; Windows uses the user's SID and a protected DACL, rejecting
reparse redirection. Unsafe storage fails closed. The bootstrap secret and TLS
private key are not fields in the descriptor.

| Adapter | Discovery and transport | Required trust |
| --- | --- | --- |
| Local native / `scry` | Protected descriptor; serialized on-demand or manual launcher; loopback WSS | Verify descriptor pin before sending secret; verify workspace in initialize |
| SSH | User-selected host and remote daemon user; remote `scry` descriptor over verified SSH; TCP forwarding or binary byte bridge, no PTY | SSH host verification plus endpoint pin/certificate and daemon token |
| Docker / Podman | Explicit existing container/user; exec byte bridge to its loopback endpoint, no PTY | Container administration channel, endpoint trust and token; container lifecycle is independent of bridge |
| Private WSS / Tailscale | Explicit profile URL and expected workspace | Trusted TLS or explicitly provisioned native pin; network ACLs do not authenticate RPC |
| Browser / phone | Direct private WSS with browser-trusted TLS; phone native adapters are optional | Exact allowed application Origin and token; no public hosting or desktop helper required |
| Browser route helper | Explicit protected loopback WSS endpoint forwards the same application messages | Helper authenticates client, checks Origin and verifies onward endpoint; no durable session ownership or general command proxy |

Profiles bind route, expected workspace and endpoint trust. Workspace or key
mismatch requires explicit trust repair before credential forwarding. Bootstrap
is restricted to the actual local loopback listener with no Origin and no
forwarded bootstrap mode; remote `scry` issues an ordinary token locally and
exports it through the protected administration channel. A byte tunnel does not
make a browser capable of raw SSH or container exec. A terminating helper
provisions an ordinary onward token and has the same authority as a trusted client.
No adapter changes application semantics or silently installs/replaces a daemon.

WSS is mandatory, loopback-only by default. The upgrade requests
`Sec-WebSocket-Protocol: scryne.rpc`; the server must select it. Reject other
paths/subprotocols before upgrading. Browser Origin is matched against an exact
configured scheme/host/port allowlist; wildcard and `null` are rejected. Absent
Origin is allowed for native clients but confers no authority. Cookies do not
authenticate commands. TLS, Origin and tokens are independent checks. Secrets
never appear in URLs, subprotocols, logs, command arguments or preview resources.

### Connection state machine

| State | Allowed actions and next state |
| --- | --- |
| Connecting | Route/TLS/upgrade complete within 10 seconds per attempt; failure → disconnected |
| Unauthenticated | One `connection.initialize` request within 5 seconds of upgrade; no batches, streams or other work; failure → error then close 1008 |
| Initialized | Authenticate and negotiate; initialize response precedes events; synchronize required resources |
| Ready | Synced resource operations; heartbeat active; terminal input additionally requires a completed attachment |
| Stale | Missing event/output history, wake or transport loss disables dependent mutations/input until reconciled |
| Draining | Existing reads, attach, input, reconciliation and termination allowed; reject new processes, jobs, saves and token issuance |
| Disconnected | Retain drafts and unknown outcomes; discard connection handles, reacquire no terminal ownership implicitly |

`connection.initialize` params:

| Field | Type / rule |
| --- | --- |
| `versions` | 1..8 Version entries |
| `requiredCapabilities`, `optionalCapabilities` | Arrays of unique strings, combined ≤ 64, each ≤ 128 bytes |
| `workspaceId` | Expected workspace Id |
| `client` | `{installationId: Id, instanceId: Id, name: string, version: string, kind: "native"\|"browser"\|"cli"}`, name/version ≤ 128 bytes |
| `auth` | `{kind: "token"\|"bootstrap", secret: string}`; 32 random bytes as 43-character unpadded base64url |

Result: `{version: Version, capabilities: [string], workspaceId: Id,
incarnation: Id, connectionId: Id, credentialId: Id, daemonVersion: string,
platform: "linux"|"macos"|"windows", state: "running"|"draining",
limits: object}`. `limits` has every key in the daemon limit table below.
Authentication failure reveals no workspace inventory. No request except initialize
can appear before its successful response. A second initialize is invalid state.

Both sides implement application heartbeat, including browsers. Client calls
`connection.ping {nonce: Id}` at most 10 seconds after its last ping; result
`{nonce: Id}` echoes it. No matching reply within 10 seconds makes the client
close and reconcile. Daemon closes after 30 seconds without a valid ping.
Ordinary traffic does not substitute for pings. Native WebSocket Ping/Pong may
supplement, never replace, this rule. Close 1000 is normal, 1002 malformed binary
protocol, 1007 invalid UTF-8, 1008 policy/authentication, 1009 size limit and 1011
server fault. A close reason is descriptive, never an operation outcome.

Reconnect retries use jittered 1, 2, 4, 8, 16, then 30-second maximum delays;
reset after 30 seconds healthy. Trust/auth/version failures require intervention.
Wake closes stale connections and resynchronizes even if the OS reports a socket
open. Known disconnect/revocation releases all its leases immediately; silent loss
has the heartbeat bound and the independent five-second input lease.

### Credentials

Each authenticated token grants the daemon user's authority, including issuance.
Installation IDs, labels and network membership are not authorization roles.

| Method | Parameters | Result / effect |
| --- | --- | --- |
| `credential.issue` | Mutation fields; `label: string` (1..128 bytes) | Operation value `{credentialId: Id, secret: string, issuerId: Id, createdAt: Time}`; durable issuance before delivery |
| `credential.list` | Page fields | Rows `{credentialId, label, issuerId, createdAt, revoked: boolean}`; never secret/verifier |
| `credential.revoke` | Mutation fields; `credentialId: Id, descendants: boolean` | `{revokedIds: [Id]}`; durable revocation, close associated connections and release control |
| `credential.reset` | Mutation fields; `rotateBootstrap: true` | Bootstrap-only; revoke all ordinary tokens and rotate protected local bootstrap file; result `{reset: true}`, then close |

The daemon stores a one-way secret verifier and lineage, never recoverable token
secrets. Issue completes synchronously with a terminal operation response; it never
returns accepted/running. Its secret is delivered only in that initial successful
response; durable outcome/event/status substitutes `{credentialId, issuerId,
createdAt, secretUnavailable: true}`. A lost issue response is resolved by
operation ID, revoking that credential, then explicit new issuance. Replays MUST
NOT issue another secret. Token listing retains revoked ancestors while children
exist. Individual revocation leaves descendants valid; subtree revocation and
issuance serialize so a new child cannot escape. Revoked/removed lineage is
retained as compact tombstones within credential admission limits.

Tokens have no automatic expiry. Delivery is authenticated and explicit; native
storage uses OS credentials or protected same-user files. Browser persistence is
opt-in in the trusted application origin; otherwise memory-only. Preview origins
have neither tokens nor recovery-store access. Revocation never rolls back
accepted side effects or deletes local drafts. Arbitrary code already executing
as this OS user is outside this security boundary.

## JSON-RPC profile, errors and operations

Each WebSocket text message contains one JSON-RPC object or batch array. Text
is UTF-8 without BOM; reject duplicate keys and excess nesting before dispatch.
Requests have `jsonrpc: "2.0", id: Id, method: string, params: object`.
Responses have the same ID and exactly one of `result` or `error`. Parse errors
and unidentifiable invalid requests use `id: null`. A valid request with a bad
parameter uses its original ID. Request IDs cannot be reused on a connection.
The server never sends requests; its notifications use `event.*` methods.

A batch has 1..16 members, executes without atomicity or ordering guarantees,
and produces one response array after all request members finish their admission
or immediate query. Empty/invalid batches follow JSON-RPC invalid-request rules.
Clients MUST NOT batch dependent actions or initialize. Valid notifications have
no response, including errors. Client notification forms are unsupported and
have no side effects; only server events omit IDs. Each valid request member
counts against admission limits. IDs in a batch must be unique. Duplicate request
IDs, including reuse from an earlier message, close with 1008 before dispatch of that message; earlier
operations remain subject to outcome lookup. A malformed member does not roll back valid members. Oversized messages are closed before
any member executes. Unknown methods return `-32601`; unknown notifications
are ignored. Invalid client notifications count toward rate limits.

### Error object

`{code: integer, message: string, data?: {kind: string, retry: string,
operationId?: Id, details?: object}}`. Message is diagnostic, ≤ 1024 bytes,
never parsed for policy. Application errors always supply `data`.

| Code | `kind` | Meaning / retry rule |
| --- | --- | --- |
| -32700 / -32600 / -32601 / -32602 / -32603 | Standard errors | Parse / request / method / params / internal error; no automatic mutation retry on internal error |
| -32001 | `unauthenticated` | No authority; reconnect after credential repair |
| -32002 | `incompatible` | Version/capability refusal; details has supported versions and missing capabilities |
| -32003 | `invalidState` | Wrong lifecycle/attachment state; reconcile |
| -32004 | `notFound` | No resource; file deletion is only established by confirmed absent location/identity |
| -32005 | `conflict` | Revision/identity/control precondition failed; details gives current revision/holder when permitted |
| -32006 | `limit` | Admission/budget exceeded; details `{resource, limit, retryAfterMs?}` |
| -32007 | `deadline` | Deadline elapsed; query accepted operation; never infer rollback |
| -32008 | `cancelled` | Work stopped; operation disposition still applies |
| -32009 | `unknownOutcome` | Missing/uncertain durable evidence; reconcile, no blind mutation replay |
| -32010 | `unstable` | Detected filesystem mutation during observation; bounded fresh retry |
| -32011 | `historyLost` | Event/output cursor unavailable; new snapshot/checkpoint |
| -32012 | `unsupported` | Known operation unavailable on adapter or capability; explicit fallback |
| -32013 | `permissionDenied` | Filesystem or scope denial; never interpret as deletion |
| -32014 | `io` | Native I/O failure; details includes portable reason and optional native diagnostic |
| -32015 | `draining` | Daemon rejects new work; reconnect after explicit replacement |
| -32016 | `operationMismatch` | Same operation ID with different semantic arguments; never execute |

`retry` is `never`, `queryOperation`, `resync`, or `backoff`. `backoff` permits
only a new read/query attempt; it does not authorize mutation replay. Standard
internal errors or a lost connection after a mutation require operation lookup.

### Admission, completion and retention

Mutation methods have these additional required fields:
`operationId: Id, operationEpoch: Id, deadlineMs: Count`. Deadline is relative
to receipt, 1..120000 ms; queries default to 10000 ms and accept optional
`deadlineMs` in the same range. A deadline bounds starting/continuing work, not
an uninterruptible OS call or rollback. Clients durably record a mutation's ID,
arguments and submitted bytes before transmission when recovery matters.

`operation.epoch {}` returns `{operationEpoch: Id, validForMs: 600000}`.
An epoch is a daemon-issued admission window, scoped to incarnation, valid ten
minutes. Obtain a new epoch for new work; store the original with a pending
operation. Lookup of a retained operation precedes epoch expiry checks. An
unknown operation with an expired/wrong-incarnation epoch is refused as
`unknownOutcome`, never executed. This prevents an old retry becoming fresh work
after deduplication records expire. Epoch expiry does not abort accepted work.

For retained operations, outcome lookup/deduplication precedes validation of
expired connection handles or current preconditions. Authentication still applies.
Daemon serializes admission by operation ID, comparing decoded semantic arguments
including method, epoch, preconditions and payload digest/length; object key
order and request ID are irrelevant, deadline remains part of the stored args.
It reserves resources and persists the operation before side effects. Admission
failure with no record guarantees this request caused no effects. Accepted
mutations return `{operation: Operation}`; immediate completion uses the same
shape. A response reporting `accepted` or `running` is not completion.

| `Operation` field | Type / rule |
| --- | --- |
| `operationId`, `method` | Id, string |
| `state` | `accepted`, `running`, `succeeded`, `failed`, `cancelled`, `unknown` |
| `disposition` | `none`, `committed`, `partial`, `unknown`; describes externally visible effects |
| `acceptedAt`, `retainUntil` | Time; retainUntil is at least 24 hours after terminal outcome, or null while active |
| `value?` | Method result on success, optional partial evidence otherwise |
| `error?` | Error object on failed/cancelled/unknown |

Transitions: admitted → accepted → running → terminal state; terminal state is
immutable. An OS effect without durable completion proof becomes `unknown`,
including after daemon restart. Never label that case failed/no-effect. A
successful save's later external overwrite does not change its successful outcome.
`event.operation {operation: Operation}` is a best-effort hint to the requesting
connection; `operation.get {operationId}` is authoritative and returns
`{operation: Operation|null}`. Null means unknown, not unexecuted. All workspace
authenticated clients may query outcomes; credentials never reveal secrets there.

`operation.cancel {operationId}` returns `{requested: boolean, operation:
Operation|null}` and is idempotent. Cancel requests cooperative stopping, not
rollback; races return the final operation. A file commit past publication
completes rather than becoming cancelled. `operation.ack {operationId}` returns
`{acknowledged: boolean}` and explicitly releases retained recovery blobs, not
the deduplication record. Only acknowledge after client recovery is safe.
`operation.recovery {operationId, part: "preimage"|"submitted"}` returns a
Stream descriptor for retained save bytes or notFound; access is authenticated.

Retain terminal operation records and unacknowledged save recovery for 24 hours;
retain active records until settled. Do not evict early to admit new work. Reserve
preimage, submitted, staging and journal capacity before save admission. Full
storage refuses new mutations visibly. Restart preserves records, but interrupted
work lacking commit proof is unknown. Clock rollback/uncertain expiry extends
retention or refuses admission; never expires deduplication early. A client that
finds no record must reconcile actual state and ask for a new explicit action,
not silently generate a new ID. Pure reads, detach, stream controls, subscription
close and cancellation are repeatable and do not create operation records.

## Binary streams and bounded scheduling

All terminal/file content uses WebSocket binary messages. One message is one
Scryne frame; WebSocket fragmentation does not change this boundary. Compression
extensions are disabled in 0.2. Control JSON never contains file or input bytes.

| Offset | Bytes | Meaning |
| --- | --- | --- |
| 0 | 1 | Envelope version, exactly 1 |
| 1 | 1 | Flags, 0 for data, 1 for final data; other bits invalid |
| 2 | 2 | Reserved zero |
| 4 | 4 | Stream number, unsigned big endian, nonzero |
| 8 | 8 | Payload byte offset, unsigned big endian |
| 16 | remaining | 0..65536 payload bytes |

Stream numbers are JSON Counts (unlike general Id handles). Daemon allocates all
numbers monotonically across both directions; zero is invalid. Exhaustion closes
cleanly before reuse. Descriptor `Stream` is `{stream: Count, direction:
"download"|"upload", kind: "file"|"upload"|"checkpoint"|"terminal",
length: U64|null, sha256: Digest|null, owner: Id}`. Owner is an upload,
attachment or read handle. A response introducing it precedes its data. Finite
download descriptors give exact length and digest; unbounded terminal stream has
both null. Every byte offset is contiguous, starting zero; wrong stream,
direction, offset, flags or exceeding granted credit closes with 1002.

Receiver calls `stream.credit {stream: Count, through: U64}`; result
`{through: U64}`. `through` is an absolute exclusive send offset, monotonic and
no more than the negotiated window beyond the receiver's consumed offset. Each
credit grant attests that at least max(0, through − window) bytes were consumed;
the sender uses that lower bound for outstanding-byte accounting. Granting more
than can be reserved is a receiver protocol violation. Start
with zero credit. Downloads wait for client credit; upload creation grants
initial `through: U64` and daemon sends `event.streamCredit {stream, through}`
as it consumes. Neither side may send beyond credit; duplicate credit is harmless.
Receivers reserve memory/disk before granting credit. Credit never obliges a
sender to allocate that much memory at once.

A finite stream ends with final flag (possibly zero bytes). Receiver verifies
length/hash before `stream.finish {stream: Count, sha256: Digest}` returning
`{complete: true}` for downloads; daemon sends `event.streamComplete {stream,
sha256, length}` for uploads and marks them ready. Partial bytes are provisional.
An unbounded terminal stream completes only on detach/end; it uses no digest or
finish. `stream.cancel {stream}` returns `{cancelled: boolean}`; after its reply
no further data is sent for that stream. Earlier in-flight bytes are discarded.
`event.streamFailed {stream, error}` invalidates partial data. Cancellation/loss
never commits a partial file or checkpoint. All transfers are connection-local;
a reconnect opens a new stream, optionally a conditional file range.

Control replies, credits, heartbeat and terminal input have priority over bulk
output; use bounded queues and round-robin among streams within each class.
After at most four bulk frames, service waiting control/input. Accounting counts
encoded buffers, decoded objects, staging, checkpoint copies and socket queues;
sharing a blob may avoid duplicate storage but not per-consumer queue accounting.
No stream credit progress for 30 seconds cancels that stream. A blocked control
queue for 10 seconds closes that client. Terminals keep running; a slow viewer
gets historyLost and a fresh checkpoint, never unlimited daemon backpressure.

`upload.open {purpose: "file"|"input", length: U64, sha256: Digest}` returns
`{uploadId: Id, stream: Stream, through: U64}`. Uploads expire 60 seconds after
completion if unused; an incomplete upload has a 30-second progress timeout.
Only the creating connection can consume one, once. Upload identity is a transport
handle, so mutation deduplication compares its verified digest/length, not its
number. A reconnect may re-upload bytes before retrying the same operation, but
MUST query its outcome first. Input is the exception: never replay uncertain input.

## Snapshots, subscriptions and shared services

The daemon owns shared project/session metadata, status and attention. A
`Row` is `{kind: string, id: Id, revision: Revision, value: object}`.
Project-configured roots and explicitly located standalone directories populate
root rows; no client assumes a root ID from its spelling. Row revisions change
when their values change, including terminal control/exit transitions. Terminal
output alone uses output sequence, without generating a shared row per cell.
Core kinds:
`project`, `session`, `attention`, `root`. Session values are defined below;
project value is `{name: string, rootIds: [Id], meta: Meta}`; attention value is
`{sessionId: Id, state: "working"|"needsInput"|"complete"|"error",
message: string, acknowledged: boolean}`; root value is `{displayPath: string,
platform: "unix"|"windows", caseSensitive: boolean}`. Names ≤ 256 bytes,
messages ≤ 4096. Reject mutations whose resulting serialized row exceeds
pageBytes before side effects; stored rows must remain individually pageable.
UI focus/layout/undo/drafts never enter these rows.

`state.subscribe {kinds: [string], resume?: {incarnation: Id, sequence: U64}}`
returns `{subscriptionId: Id, mode: "snapshot"|"resume", sequence: U64,
snapshotId?: Id}`. Sequence is a workspace-wide event journal counter within
the incarnation. Resume requires the same kinds/filter as the client's retained
state; changing filters requires a snapshot. A client cannot reuse a cursor
from another workspace or resource family. Without retained matching history
use snapshot mode, never silently drop a gap. The snapshot captures immutable state at sequence S and
queues events after S. `state.page {snapshotId, cursor?: Id, limit?: Count}`
returns `{rows: [Row], nextCursor: Id|null, sequence: U64}`. First cursor is
absent. Limit defaults to 100, maximum 200; pages also obey byte limits, never
split a row. Stable cursors expire after 60 seconds; expiry requires restarting
the snapshot. No all-sessions response may grow without bound.

After staging all pages, client calls `state.ready {subscriptionId, sequence}`
with S; result `{ready: true}` precedes queued `event.state {subscriptionId,
sequence: U64, changes: [{action: "put"|"remove", kind: string, id: Id,
row?: Row}]}`. Put includes the whole Row, remove omits it. Sequence increments
by one per journal event; filtered-empty events preserve its cursor. Clients
apply each event atomically and ignore already applied sequences. Resume starts at the supplied sequence and also waits
for state.ready. A missing sequence, unknown mandatory kind or buffer overflow
emits `event.resyncRequired {subscriptionId, reason}` and stops delivery. Client
retains a stale view until a new complete snapshot can replace it atomically.
`state.close {subscriptionId}` returns `{closed: boolean}` and releases buffers.
A connection must finish initial core project/session/attention/root sync before
shared mutations and terminal input; read-only file discovery may run earlier.

Page fields for `credential.list`, `file.list`, future services are
`cursor?: Id, limit?: Count`; response `{items: [object], nextCursor: Id|null,
snapshotId: Id}`. Cursors bind original query/authority/incarnation; additional
arguments cannot change between pages. Same 60-second/200-item/byte rules apply.

| Method / family | Authority, precondition and outcome |
| --- | --- |
| `project.put` | Mutation fields; `projectId: Id, expectedRevision: Revision\|null, value: project value`; null creates only if absent; success `{row: Row}`; revision conflict preserves other client's changes |
| `session.metadata` | Mutation fields; `sessionId, expectedRevision, meta: Meta`; success `{row: Row}`; cannot mutate process/control through metadata |
| `attention.ack` | Mutation fields; `attentionId, expectedRevision`; success `{row: Row}`; newer attention conflicts and remains unread for every client |
| `file.list` | `location: Location` plus Page fields; immutable observed entries `{name: Name, kind: "file"\|"directory"\|"symlink"\|"other", file?: FileRef}`; later mutations require fresh checks |
| Git | Daemon repository IDs/locations and explicit argument schemas; reads use pages/streams, commands use operations and expected repository observation; direct Git/external writes can cause conflicts/unknown effects |
| Search | Daemon query execution under roots; bounded cancellable operations and paginated or streamed results; results bind observed revisions and may become stale |
| Monitoring | Daemon persists status/attention even with zero UIs; subscriptions deliver observations, acknowledgments require observed revision |
| Preview resources | Scoped file methods below; no daemon authority over editor mode, HTML or Mermaid rendering |

Git/search command catalogs are extensions, not unspecified methods clients may
call. Every added method MUST define its capability, argument/result schema,
authority, mutation preconditions, operation disposition, cancellation boundary,
page/stream ownership and cost limits. Queries of mutable external state never
promise a transaction spanning files or repositories. Errors after subprocess
side effects must report partial/unknown effects. Job output uses the same bounded
stream machinery; disconnect is not implicit process cancellation unless that
particular advertised operation explicitly declares it.

## Terminals

### Lifecycle and control

Session value: `{projectId: Id, argv: [string], cwd: Location, meta: Meta,
state: "starting"|"running"|"ending"|"exited"|"lost", size: Size,
control: Control, exit: object|null, history: "available"|"unavailable"}`.
`Control` is `{generation: U64, holder: Id|null, leaseRemainingMs: Count}`;
holder is a connectionId and remaining time is an observation, never permission
to bypass a server check. Exit is `{code: integer|null, signal: string|null,
endedAt: Time, reason: string}`. Lost means process continuity cannot be proved;
a new process never reuses a session identity.

| Method | Parameters beyond common fields | Result / transition |
| --- | --- | --- |
| `terminal.create` | Mutation fields; `projectId, argv: [string], cwd: Location, env: object, size: Size, meta: Meta` | `{sessionId: Id}` after successful process launch; accepted/running while launching; failed/unknown if spawn cannot be proved; creation deduplicates by operation ID |
| `terminal.attach` | `sessionId: Id, resume?: {incarnation: Id, checkpointId: Id, sequence: U64}` | Attachment descriptor below; running or retained exited session; viewing never acquires control |
| `terminal.ready` | `attachmentId: Id, checkpointId: Id, sequence: U64` | `{ready: true}` only after complete reconstruction; enables deliberate input and live output |
| `terminal.detach` | `attachmentId: Id` | `{detached: boolean}`; cancels its streams; releases that connection's control when its last session attachment closes; no process termination |
| `terminal.takeControl` | Mutation fields; `attachmentId, expectedGeneration: U64, size?: Size` | `{control: Control}`; explicit user takeover, compare generation then replace holder atomically |
| `terminal.input` | Mutation fields; `attachmentId, expectedGeneration: U64, acquireIfFree: boolean, uploadId: Id, size?: Size` | `{control: Control, deliveredBytes: U64}`; success means all bytes written to PTY, not command execution |
| `terminal.resize` | Mutation fields; `attachmentId, expectedGeneration, size` | `{size: Size}`; holder only; no lease extension |
| `terminal.release` | Mutation fields; `attachmentId, expectedGeneration` | `{control: Control}`; conditional release; stale generation conflicts |
| `terminal.end` | Mutation fields; `sessionId, expectedRevision: Revision, force: boolean` | `{sessionId}` once process termination is confirmed; graceful request waits up to deadline, force is explicit; exit event publishes actual result |
| `terminal.remove` | Mutation fields; `sessionId, expectedRevision` | `{removed: true}` for exited/lost session only; explicit deletion of metadata/history/attention |

Process arguments/env combined are at most 64 KiB; ≤ 256 args/env entries each,
strings cannot contain NUL. Native launch adapter interprets shell/target
environment; it never assumes the client's paths. Unavailable PTY, process,
thread or descriptor capacity returns limit/io without crashing the daemon.

At daemon monotonic time ≥ lease deadline, expire the holder and increment
generation before checking any request. Acquiring free control requires
`acquireIfFree: true`, current free generation and nonempty input; first admitted
request wins. A stale former holder does not acquire implicitly. Held input
requires matching generation and connection; someone else's input conflicts even
with acquireIfFree. Takeover increments generation and grants five seconds even
without input. Accepted nonempty input extends expiry to five seconds from
admission. Attach, view, resize and heartbeat neither acquire nor extend it.
Release/expiry/disconnect increments generation. Duplicate operation lookup never
extends the lease. No connected controllers means every terminal is free.

Validate entire uploaded input, reserve queue space and recheck generation at
input admission. Already admitted bytes may be delivered after takeover; never
claim takeover retracts them. Unaccepted queued requests with old generations
fail without writing. PTY short writes report `failed/partial` with
`deliveredBytes`; an uncertain write reports `unknown` and best-known count.
Never retry a remainder automatically. Lost acknowledgments are visible uncertainty;
query the operation but do not replay input, even when bytes might not have arrived.
Client-held definitely-unsent input is bounded and discarded with visible notice
on connection/checkpoint/control invalidation. New deliberate input may acquire
free control after synchronization; reconnect alone cannot.

Terminal exit closes live output after final model updates, keeps exit/attention
rows and retains final reconstruction for 24 hours under a 1 GiB workspace budget.
Evict oldest exited histories first; leave `history: "unavailable"`. Failed
persistence has the same visible marker. Acknowledging resolved exit attention
may release resolved exit metadata; never clear newer attention. Daemon crash,
reboot or container stop does not promise live process survival.

### Reconstruction and output

The daemon parses PTY output and owns canonical terminal state. `screen-v1`
transmits presentation state rather than replaying arbitrary escape bytes into
a client-specific parser. Clients encode deliberate keys/paste using the modes
in that state. Unsupported protocols are reported; the wire has no Rust terminal
engine snapshot. The [xterm control reference](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html)
is background for the mode names, not a serialized-state definition.

Attachment result is `{attachmentId: Id, checkpointId: Id, sequence: U64,
mode: "checkpoint"|"resume", historyGap: boolean, control: Control,
checkpoint?: Stream, output: Stream, features: [string], limitations: [string]}`.
Checkpoint mode captures state after output sequence S; both streams are announced
but output is withheld until terminal.ready at S. Resume is permitted only when
the client retains the complete state for checkpointId/sequence and all subsequent
updates remain in history. Otherwise return checkpoint mode and historyGap true.
Partial checkpoint bytes never qualify for resume. Attach itself returns invalidState
when final history is unavailable; the session row remains discoverable.

Checkpoint stream is UTF-8 JSON `Screen`, with the finite stream digest/length.
The daemon snapshots atomically relative to output changes. Both screens and
scrollback are in oldest-to-newest row order; cells have explicit geometry so
clients need not agree on Unicode width tables.

| `Screen` field | Schema and semantics |
| --- | --- |
| `format`, `size` | Literal `screen-v1`, Size |
| `primary`, `alternate` | Arrays of exactly size.rows RowData objects |
| `scrollback` | Array of RowData, ≤ 10000, primary only; older rows may be dropped with historyGap |
| `active` | `primary` or `alternate` |
| `cursor` | `{row: Count, col: Count, visible: boolean, shape: "block"\|"underline"\|"bar", blink: boolean}`, zero-based in active screen |
| `title` | string ≤ 4096 bytes, plain text |
| `modes` | `{applicationCursor: boolean, applicationKeypad: boolean, bracketedPaste: boolean, focusEvents: boolean, mouse: "off"\|"x10"\|"button"\|"drag"\|"any", mouseEncoding: "legacy"\|"utf8"\|"sgr"\|"urxvt"}` |
| `palette` | Exactly 256 `#rrggbb` strings; `defaultForeground`, `defaultBackground` are separate `#rrggbb` Screen fields |

`RowData` is `{wrapped: boolean, cells: [Cell]}`, exactly size.cols cells.
`Cell` is `{text: string, width: 0|1|2, foreground: Color, background: Color,
flags: [string], link: string|null}`. Color is `"default"`, a palette Count
0..255 or `#rrggbb`. Flags are unique members of `bold`, `dim`, `italic`,
`underline`, `doubleUnderline`, `blink`, `inverse`, `hidden`, `strike`.
Width 2 is followed by width 0 with empty text; it cannot start in the last
column. Ordinary blank is width 1 with a space. Text ≤ 256 UTF-8 bytes per cell;
a wider combining cluster renders a replacement and reports a limitation. Link
≤ 2048 bytes; links require explicit safe navigation, never command execution.
Scrollback rows use current width; resize reformats them daemon-side. Cursor
position, wrap flags, palette and alternate screen are part of reconstruction.

Output stream is repeated `4-byte big-endian length + UTF-8 JSON Update` records,
records may span binary frames. Update length ≤ 1 MiB, reserved before decode.
`Update` is `{sequence: U64, changes: [Change]}`. Allowed Change objects:

| `type` | Remaining fields and effect |
| --- | --- |
| `row` | `screen: "primary"\|"alternate", index: Count, row: RowData`; replace row |
| `scrollback` | `drop: Count, append: [RowData]`; drop oldest then append, within limits |
| `state` | Any subset of cursor/title/modes/active/palette/defaultForeground/defaultBackground; replace supplied whole field |
| `bell` | No fields; one notification, no persistent state |

Updates are atomic, sequential S+1 onward. A resize or update exceeding one record
requires a replacement checkpoint, not a truncated delta. For replacement daemon
sends `event.terminalReset {attachmentId, reason}` after the last valid update,
stops old streams and invalidates readiness; client calls terminal.attach again
and keeps old display visibly stale until the new checkpoint is fully validated.
The new attachment replaces the old for that connection/session. Repeated loss
mid-checkpoint never clears or half-replaces the old screen. After stream.finish,
client atomically publishes checkpoint, calls terminal.ready, then applies output.
Missing sequence/digest mismatch has the same reset path, with control input disabled.

Baseline features are `cells`, `scrollback`, `alternate-screen`, `cursor`,
`palette`, `title`, `links`, `input-modes`. It does not promise images/sixel,
kitty graphics/keyboard, arbitrary OSC effects, clipboard, or terminal-engine
internal state. Limitations identifies these plus observed unsupported sequences;
unsafe OSC commands never execute in the client. Unknown output features require
an extension, not silently interpreted raw escape data. Bounds include live
canonical state, pending snapshots and per-client copies; if required state cannot
fit, show resource-limit/history-gap, trim oldest scrollback first and reject
new attachments/sizes rather than silently corrupt reconstruction.

## Files and conditional saves

### Observations, reads and watches

| Method | Parameters | Result |
| --- | --- | --- |
| `file.locate` | Exactly one of `location: Location` or `nativePath: string`; optional `previousFileId: Id` | `{file: FileRef, identity: "proven"\|"uncertain"\|"replaced"}`; nativePath ≤ 32768 bytes, explicit user-selected host path only; may register its parent as a standalone root |
| `file.stat` | `file: FileRef, knownSha256?: Digest` | `{version: FileVersion, hashMatches: boolean\|null}`; null if no known digest; complete fresh observation, not watcher/mtime-only |
| `file.read` | `file: FileRef, expectedRevision: Revision, offset: U64, length: Count, scopeId?: Id` | `{version: FileVersion, offset: U64, length: Count, stream: Stream}`; length 0..4 MiB within EOF; stream digest describes range bytes, version digest describes whole file |
| `file.watch` | `files: [FileRef]` (1..200) | `{subscriptionId: Id, sequence: "0"}`; revalidate after registration to close initial read/watch race |
| `file.unwatch` | `subscriptionId: Id` | `{closed: boolean}` |

File watches send `event.file {subscriptionId, sequence: U64, changes:
[{fileId: Id, kind: "changed"|"deleted"|"renamed"|"replaced"|"unknown",
location?: Location}]}`. Sequences start at 1 and increment per subscription.
Watcher overflow sends event.resyncRequired and stops the subscription. Watches
are hints, not complete history or proof of current content; re-stat on reconnect,
wake, gap and before saving. A deleted event requires confirmed absence; permission
errors are unknown, never deleted. Rename includes location only with proven
identity; otherwise report unknown/replaced. Watches do not follow a replacement
as though it were the original file.

SHA-256 covers exact stored bytes including BOM, line endings and final newline,
without text decoding, Unicode normalization or compression. Hashes are lowercase
hex. A revision binds file identity, checked native metadata, length and observed
content digest within the incarnation. Stable repeated observations may reuse a
revision; clients rely only on equality, never timestamps for concurrency.

The daemon opens the intended identity, observes metadata before/after reading,
hashes exactly the bytes staged, and rechecks before publishing FileVersion.
Use at most two attempts per request and its deadline. Detected change returns
unstable with no authoritative version; partial streams are discarded. Revisions
are minted only after observation. Reads validate expectedRevision against a
fresh observation and stage the requested range before announcing its descriptor.
If changed, return conflict without a stream. Large files can be read as ranges,
all bound to the same whole-file revision; invalidate the assembled result on
any conflict. Cached observations alone do not satisfy these checks.

`consistency: checked` cannot exclude undetected in-place racing writes, including
mixed reads; the digest still describes precisely the observed bytes. Only the
negotiated snapshot capability may report `snapshot`, which promises coherent
bytes from one filesystem snapshot. No universal atomic filesystem guarantee is
implied. File symlink/reparse traversal and identity checks use opened handles;
identity uncertainty after restart/unobserved rename is exposed and requires
explicit target reconciliation. A matching digest never establishes identity.

### Save state machine

`file.save` has Mutation fields plus:

| Field | Type / meaning |
| --- | --- |
| `target` | FileRef for replace; Location for create |
| `mode` | `replace` or `create` |
| `expectedRevision` | Revision for replace, null for create-if-absent |
| `uploadId` | Ready file-purpose upload; exact encoded intended bytes |
| `sha256`, `length` | Digest, U64 matching verified upload |

Success value is `{version: FileVersion, effect: "written"|"unchanged"|"created"}`.
Create returns a new file identity. Replace preserves logical identity while
rebinding its native file. A native metadata/permission preservation failure
returns a visible error, never silently changes mode/owner. Media type is a hint;
clients preserve encoding and line endings unless the user deliberately changes
them. Unsupported encodings stay preview/export resources.

| State / boundary | Required behavior |
| --- | --- |
| Local preparation | Commit operation identity, target, precondition, base, submitted bytes and local generation to client recovery before sending; visible failure prevents claiming recoverable save |
| Uploading | Verify complete length/digest before admission; interrupted uploads have no filesystem effects |
| Admitting | Reserve bounded preimage/submitted/staging/journal capacity; serialize daemon writers to target; persist operation |
| Checking | Fresh identity/revision/byte observation; mismatch fails with conflict and disposition none; detected instability fails unstable |
| Staging | Retain checked preimage and submitted bytes; preserve supported metadata; recheck target immediately before publication |
| Publishing replace | Atomic replacement where supported; fail unsupported if safe publication unavailable; final check/replace race with external writers remains possible |
| Publishing create | Atomic no-replace publication, including against symlink/reparse targets; existence conflict never overwrites; unsupported filesystem fails unsupported |
| Verifying | Reopen intended target, verify resulting identity/bytes; detected external interference records unknown or partial evidence, never a false uncomplicated success |
| Completing | Persist result before reporting succeeded/committed; unchanged is allowed only after exact byte comparison and normal identity/revision checks |

An explicit Save after undo still invokes file.save. Hash equality alone cannot
complete an unchanged save: daemon compares staged bytes with checked file bytes.
At the publication boundary cancellation cannot undo a write. Missing parent,
sharing violation, permission loss or full storage preserves client recovery;
there is no fallback target or truncation. The retained preimage and submitted
copy cover the checked versions, not an external version lost in an undetected
check/replace race. Post-write observation cannot guarantee what an external
writer will do after success. A later change is a new conflict, not retroactive
failure of a confirmed save.

After lost reply query operation.get, even if file.stat matches submitted hash.
Succeeded updates the confirmed base; newer local edits remain edited. Failed
with no effects retains draft and offers resolution; partial/unknown/absent
record requires comparing actual identity/revision/content and retained recovery.
A new explicit Save after reconciliation uses a new operation ID and fresh
precondition. Never infer old success from equal bytes or retry an unknown write
with a new ID automatically.

### Client editing and deletion recovery

The shared client core owns the following state machine; there is no daemon
`editMode`, merge or autosave command. Each document stores mode, local generation,
base bytes/hash/revision, draft, remote candidate and pending operations. Views
share that document within an installation. Different devices have independent
drafts; handoff requires Save/export.

| Trigger | Local transition |
| --- | --- |
| Open | Preview; validated saved bytes or visibly unvalidated offline bytes |
| First change | Protect base and draft, enter edit mode, increment generation |
| Undo to base / remote matches draft | Stay edited and retain recovery, even with zero diff |
| Remote hash equals base, same proven identity | Reuse retained bytes without download/diff; update observed revision; preserve draft and pending outcomes |
| Hash differs in preview | Conditional fetch and refresh only if identity/revision/local generation/mode still match |
| Hash differs while edited | Fetch remote conditionally; offer base/local/remote merge preview without changing draft |
| Explicit Apply merge | Validate preview generation and remote revision; apply undoably and adopt remote as base; overlaps need resolution; later Save still explicit |
| Confirmed Save for current generation | Move saved bytes to preview, commit recovery transition, release ordinary draft/base/pending copies; file remains open |
| Save for older generation | Submitted generation becomes base, newer edits remain edited and protected |
| Failed/unknown Save | Stay edited, keep draft and operation record; do not close |
| Manual close edited file | Save / Discard / Cancel; Save closes only on confirmed current-generation success; Discard releases recovery explicitly; Cancel stays open |
| Close one shared view | Remove only that view; do not discard recovery used by other views |
| UI shutdown/crash | Keep edited records, pending saves and deletion copies; never implicit Save or Discard |
| Confirmed deletion | Keep open bytes, protect complete available restoration content, label deleted; offer Close or Save and restore |
| Save and restore | Explicit create-if-absent at original location; new identity on success; concurrent recreation conflicts; missing complete bytes disables restore |

Deleted previews keep a separate protected deletion record; they do not become
edited merely by deletion. Their explicit last-view Close releases restoration
bytes. Deleted edited files retain Save/Discard/Cancel. Shutdown is not explicit
Close. Restores with newer typing remain edited; failed/unknown restores retain
bytes. Replacement, even equal-content, requires target reconciliation. Offline
failure is not evidence of deletion.

Commit local recovery atomically at least every two seconds during continuous
changes, on mode/identity transitions and with a final orderly-shutdown attempt.
This is periodic checkpointing, not indefinitely delayed debounce. Store workspace,
file/location/encoding, base/draft/generation, mode, pending save/merge and deletion
metadata. Preserve undo base associations needed to interpret undo; unlimited
persistent undo history is not required. One GiB per installation includes bases,
drafts, submitted generations, deletion records and temporary atomic-write space.
No TTL or silent eviction. On quota/write/missed-deadline failure keep the last
committed record and current in-memory content, show impaired recovery and offer
Save/export/free-space actions. Do not delete another draft. Restoration reports
last successful checkpoint; lost time after a failed commit is not covered by
the two-second bound. Browser clients request and disclose
[durable storage availability](https://storage.spec.whatwg.org/#persistence);
suspension and rejected storage cannot promise timer or persistence guarantees.

## Preview scopes, resources and caches

The trusted client broker opens a read scope; renderers never hold credentials or
issue daemon RPC. Scope constrains content-originated fetches, not the authority
of the authenticated developer. Scope IDs are connection-local, expire after ten
minutes without broker use, and are reacquired after reconnect.

| Method | Params | Result |
| --- | --- | --- |
| `preview.open` | `source: FileRef`, exactly one of `projectId: Id` or `directory: Location` | `{scopeId: Id, roots: [Location], expiresInMs: 600000}`; project roots or explicitly opened standalone directory |
| `preview.resolve` | `scopeId, source: FileRef, reference: string` (≤ 8192 bytes), `purpose: "document"\|"asset"` | `{kind: "workspace", file: FileRef, fragment: string\|null}` or `{kind: "external", url: string}` or `{kind: "fragment", fragment: string}` |
| `preview.close` | `scopeId` | `{closed: boolean}`; invalidate renderer broker handles |

Reference parsing follows [URI reference syntax](https://www.rfc-editor.org/rfc/rfc3986.html).
`preview.open` verifies that source is inside the selected scope, and resolve
rechecks source identity/location and scope before interpreting a reference.
Resolve relative to source's daemon location, never cache file, current UI cwd or
client localhost. Decode percent escapes once before path validation; reject
encoded separators, NUL, malformed encodings and invalid native components.
Normalize dot segments then verify every opened target stays under an allowed
root, including symlink/reparse traversal and replacement races. Root-absolute
paths are resolved on the daemon only if within scope. Cross-workspace targets,
escaping traversal and outside absolute paths return permissionDenied, requiring
explicit user navigation and a new scope. Query strings on workspace file
references are unsupported; fragment is separate and does not affect file bytes.
An empty reference identifies source; a fragment-only reference needs no fetch.
HTTP(S) references return external without fetching; other schemes are unsupported.
External assets are blocked even if reference parsing succeeded.

`file.read` with scopeId revalidates scope at the opened-handle boundary on every
range; resolution does not grant everlasting access. On rename re-resolve relative
resources from the proven new location. Resource broker handles are opaque,
preview-bound and expire on close; they contain no raw privileged filesystem URL.
No separate HTTP file server is required. Fragments, scroll positions and
navigation history are client state, never daemon session state.

| Client budget/policy | Default and overflow |
| --- | --- |
| Disposable disk | 512 MiB per installation, including shared assets and ranges; evict LRU idle blobs first, bypass disk cache if active content occupies budget |
| Idle lifetime | 30 minutes from last active reference release; expiry removes bytes, not location/history |
| Encoded active memory | 128 MiB across views/assets/transfers; pause/cancel background fetch, show load limit |
| Rendered/decoded memory | 256 MiB total, 64 MiB per image; unload hidden content or show limit fallback |
| Full text/HTML document | 16 MiB; bounded range/source viewing or export above limit |
| Fetch concurrency | 8 per client, chunks ≤ 4 MiB within active budget |
| Navigation | 200 locations per view; drop oldest history entry, never edited recovery |
| Cache journal | Active-reference heartbeat at most every 2 seconds; dead-run liveness expires after 10 seconds |
| Protected recovery | Separate 1 GiB; no TTL, no silent eviction; admission failure visible |

These are finite client defaults; lower device quotas are visible and explicit
finite increases are allowed. Active references suspend idle TTL but do not
exempt memory/disk from quotas. Shared resource references span views and live
runs; an idle document's cached dependency list does not pin images. Last view
close/navigation/shutdown writes idle time. Crash releases dead-run references at
last durable heartbeat, not at next launch. Suspended runs reacquire/revalidate
after ten seconds. Corrupt timestamps, clock rollback or uncertain elapsed time
expire disposable bytes conservatively; they never delete recovery. Restoring a
tab alone does not pin bytes while the UI is absent.

Reopen/back/forward first applies expiry/quota rules, resolves identity and asks
file.stat for the current digest. Retained equal bytes are reused; missing bytes
must be fetched regardless of equal hash. Offline retained content is labeled
unvalidated with last validation time; expired/evicted bytes are unavailable,
missing assets have placeholders. Navigation survives independently. Watch gaps
and wake revalidate. Fetch/render jobs capture identity/revision/document generation;
late results cannot replace an edited buffer, a navigated document or a newer
render. Editing protects the base before releasing disposable references.
Discarded draft bytes never enter the saved-preview cache.

Markdown raw HTML is sanitized to passive content. Standalone HTML/CSS/scripts
run in a credential-free isolated renderer with scoped broker reads, no host
bridge, trusted-origin storage, forms, popups, top-level navigation, service
workers or automatic external network access. External HTTP(S) links open the
system browser only after user action. Other schemes need a separate explicit
user command. HTTP caches/service workers must not retain hidden copies beyond
these budgets. Kill unresponsive HTML execution after five seconds without a
watchdog response; show retry/source fallback. A platform without execution
isolation/termination supports passive HTML and discloses scripts disabled.

Mermaid is entirely client rendering. Baseline families: flowchart, sequence,
class, state, entity-relationship, Gantt and pie. Clients expose bundled version
and supported families in their own renderer information, not daemon authority.
Enforce 64 KiB UTF-8 input, 500 nodes/1000 edges before layout, two seconds per
render, two concurrent workers, 4 MiB sanitized output charged to render memory.
Use strict security, no callbacks, HTML labels, includes or remote loads; document
directives cannot weaken it. Invalid/unsupported/oversized/timed-out diagrams
show source and error; source remains editable. Changes cancel stale renders and
use the same generation checks. Development-server origins and port tunnels
require explicit routes; workspace localhost is never client localhost.

## Availability and resource limits

`daemon.inspect {}` returns `{state: "running"|"draining", revision: Revision,
sessions: Count, operations: Count}`. To stop, paginate synchronized session rows
and call `daemon.stop` with Mutation fields, `expectedRevision: Revision` from
inspect and `sessionIds: [Id]` explicitly confirmed by the user. Any new session
or accepted operation changes inspect revision and refuses stale confirmation.
Compare this revision before admitting the stop/retire operation itself; its own
admission does not invalidate its precondition. Draining also rejects new
project/session metadata mutations; status updates and acknowledgments continue.
Success means the confirmed scope is terminated and state flushed; final outcome
is persisted before close, and can be queried on next start. Unknown remains
possible after a crash. `daemon.retire` with Mutation fields and expectedRevision
enters draining (success `{state: "draining"}`); it does not kill processes.
Retired daemon exits only after sessions/accepted operations drain, then closes
viewers. Empty ordinary daemon never exits merely because it is idle.

Only one daemon holds the workspace writer lock. Replacement waits for retirement
or explicit stop; incompatible clients report the running version. No connection
helper or UI silently upgrades it. UI/network/helper failure leaves sessions
running. Daemon failure marks unproved processes lost, never claims reattachment.
Workspace identity and durable metadata survive restart; incarnation handles do
not. Restarting a tool or resuming its conversation is explicit new launch.

| Platform | Required lifecycle boundary |
| --- | --- |
| Linux | Native PTY/process groups; manual/on-demand detached startup, optional user service; sign-out persistence only with tested deployment configuration |
| macOS | Native PTY/process groups; manual/on-demand, optional launchd user agent; login-session agent alone does not promise sign-out survival |
| Windows | Native ConPTY/process/job handling; daemon not in UI kill-on-close job; optional configured user-context service/task, tested sign-out behavior |
| Container | Independent launcher/supervisor, not exec bridge lifetime; mounted durable state if needed; container shutdown ends live processes |

Limits below are mandatory defaults and the `limits` keys in initialize.
Administrators may configure finite lower/higher budgets; advertise exact values.
The 24-hour operation retention minimum cannot be lowered.
Hard wire bounds (message/frame/field encoding, batch count and nesting) cannot
be increased without a protocol revision. Admission considers both local and
global limits before allocating or causing effects. MiB/GiB use powers of 1024;
wire byte values are JSON Counts unless U64 explicitly noted.

| Key | Default | Overflow / accounting |
| --- | --- | --- |
| `textMessageBytes` | 1048576 | Reassembled text/batch; close 1009 before dispatch |
| `binaryPayloadBytes` | 65536 | Excludes 16-byte header; close 1009 |
| `jsonDepth`, `batchItems` | 32, 16 | Reject before expensive decoding/dispatch |
| `connections`, `unauthenticatedConnections` | 32, 8 | Per daemon; refuse upgrade; not reserved for an IP |
| `authAttemptsPerMinute` | 60 | Per daemon and peer, burst 10; HTTP 429 then backoff; no secret-bearing diagnostics |
| `requestsPerConnection`, `requestsGlobal` | 32, 256 | In-flight request members; limit before dispatch |
| `requestsPerSecond` | 100 | Per connection token bucket, burst 200; repeated abuse closes 1008 |
| `subscriptionsPerConnection`, `subscriptionsGlobal` | 32, 512 | Includes file watches and state subscriptions |
| `scopesPerConnection`, `scopesGlobal` | 32, 512 | Preview scope admission; expire idle scopes and refuse excess |
| `eventHistoryBytes`, `eventHistoryMs` | 8388608, 60000 | Per daemon, earliest threshold drops history; slow subscriptions resync |
| `snapshotBytes`, `snapshotMs` | 16777216, 60000 | Per snapshot immutable rows; limit or expired cursor, no partial publication |
| `pageBytes`, `pageItems` | 262144, 200 | Per page; oversized single row fails limit, never silently disappears |
| `streamsPerConnection`, `streamsGlobal` | 16, 128 | Includes both directions, terminal and checkpoint streams |
| `streamWindowBytes` | 262144 | Per stream outstanding credit; bounded staging/socket accounting |
| `connectionQueueBytes`, `controlReserveBytes` | 8388608, 262144 | Reserve is inside queue; bulk cannot consume it; stalled control closes after 10 s |
| `daemonMemoryBytes` | 536870912 | All protocol queues, parsed state, terminal models, snapshots, worker buffers; refuse admission, shed slow viewers, never unbounded allocation |
| `sessions` | 128 | Live processes; refusal leaves current sessions running |
| `terminalStateBytes`, `checkpointBytes` | 16777216, 33554432 | Per canonical session / encoded complete checkpoint; trim oldest history, report limits, reject unsupported size/attach |
| `checkpointsPerSession`, `checkpointBytesGlobal` | 2, 134217728 | In-progress immutable copies; share identical snapshots; cancellation releases partial copies |
| `terminalHistoryBytes`, `terminalHistoryMs` | 8388608, 30000 | Per live session delta ring; missing output requires checkpoint |
| `terminalInputBytes`, `terminalInputQueueBytes` | 4096, 65536 | Per input / per session admitted but not fully written input; all uploads also charged, reject before lease/input admission |
| `clientHeldInputBytes` | 4096 | Shared client core definitely-unsent buffer; visible overflow, never replay uncertain bytes |
| `fileChunkBytes`, `saveBytes` | 4194304, 16777216 | Range / submitted save bound; explicit error, not truncation |
| `fileObservationBytes` | 1073741824 | Maximum file size for baseline hash observation; larger file returns limit; explicit finite configuration may increase |
| `uploadsPerConnection`, `stagingBytes` | 8, 268435456 | Ready and receiving uploads; staging is daemon disk, includes files and input; expiry/cancel frees it |
| `activeOperations`, `operationRecords` | 128, 100000 | Durable admission reservation; no unexpired record eviction |
| `operationRecoveryBytes` | 1073741824 | Daemon disk preimage/submitted/temp/journal accounting; refuse saves before effects when full |
| `operationRetentionMs` | 86400000 | Minimum outcome/recovery retention absent explicit blob ack; dedup record retained regardless of ack |
| `exitHistoryBytes`, `exitHistoryMs` | 1073741824, 86400000 | Disk; oldest exited terminal content evicted first with marker |
| `credentials`, `sharedRows` | 4096, 100000 | Includes revocation lineage / durable metadata and attention; reject new records until explicit safe cleanup |

Adapters additionally enforce finite process/thread/fd/disk budgets; OS exhaustion
returns a portable limit/io result. No worker/thread-per-request growth outside
the global request/memory budgets. Terminal history and checkpoint allocations
also count toward daemonMemoryBytes: per-resource limits are ceilings, not
reservations allowing their sum to exceed the global limit. Slow input consumers
cannot fill unbounded PTY queues; partial delivery is reported through operations.

## Concrete exchanges and interruption walkthroughs

Each JSON line is one text message, except an array which is one batch. Direction
is stated in prose. Binary descriptions use the header layout above. Omitted
exchanges are explicitly described; examples do not introduce optional fields.

### Initialize, unsupported and malformed requests

Client over verified WSS sends (example secret is a placeholder, not usable):

```json
{"jsonrpc":"2.0","id":"r1","method":"connection.initialize","params":{"versions":[{"major":0,"minor":2}],"requiredCapabilities":[],"optionalCapabilities":["file.snapshot-v1"],"workspaceId":"w1","client":{"installationId":"installA","instanceId":"runA","name":"scry","version":"0.2","kind":"cli"},"auth":{"kind":"token","secret":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}}}
```

Daemon returns the initialize schema, all effective limit keys and selected
capabilities; client checks workspace/incarnation, syncs core rows and obtains
an operation epoch `e1`. A version-only 0.1 client receives this response then
close 1008; an authenticated ready connection can also receive these errors:

```json
{"jsonrpc":"2.0","id":"r1","error":{"code":-32002,"message":"No compatible level","data":{"kind":"incompatible","retry":"never","details":{"versions":[{"major":0,"minor":2}],"missingCapabilities":[]}}}}
{"jsonrpc":"2.0","id":"r2","method":"terminal.frobnicate","params":{}}
{"jsonrpc":"2.0","id":"r2","error":{"code":-32601,"message":"Method not found"}}
{"jsonrpc":"2.0","id":"r3","method":"file.read","params":{"expectedRevision":7}}
{"jsonrpc":"2.0","id":"r3","error":{"code":-32602,"message":"File reference, revision string and range required"}}
```

A raw text message containing only `{` receives:

```json
{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON"}}
```

Notifications never elicit replies; batch ordering is not application ordering:

```json
[{"jsonrpc":"2.0","id":"r4","method":"connection.ping","params":{"nonce":"n1"}},{"jsonrpc":"2.0","method":"terminal.frobnicate","params":{}}]
[{"jsonrpc":"2.0","id":"r4","result":{"nonce":"n1"}}]
```

### Snapshot gap and terminal creation uncertainty

```json
{"jsonrpc":"2.0","id":"r5","method":"state.subscribe","params":{"kinds":["project","session","attention","root"]}}
{"jsonrpc":"2.0","id":"r5","result":{"subscriptionId":"sub1","mode":"snapshot","sequence":"41","snapshotId":"snap1"}}
{"jsonrpc":"2.0","id":"r6","method":"state.page","params":{"snapshotId":"snap1","limit":100}}
{"jsonrpc":"2.0","id":"r6","result":{"rows":[],"nextCursor":null,"sequence":"41"}}
{"jsonrpc":"2.0","id":"r7","method":"state.ready","params":{"subscriptionId":"sub1","sequence":"41"}}
{"jsonrpc":"2.0","id":"r7","result":{"ready":true}}
{"jsonrpc":"2.0","method":"event.resyncRequired","params":{"subscriptionId":"sub1","reason":"history capacity exceeded"}}
```

Client keeps its stale view, opens a new snapshot and stages every page before
publication. On a workspace with synchronized project `p1` and root `root1`:

```json
{"jsonrpc":"2.0","id":"r8","method":"terminal.create","params":{"operationId":"opCreate","operationEpoch":"e1","deadlineMs":10000,"projectId":"p1","argv":["sh"],"cwd":{"workspaceId":"w1","rootId":"root1","segments":[]},"env":{},"size":{"cols":80,"rows":24},"meta":{}}}
```

If the reply is lost, reconnect and lookup, not a second launch:

```json
{"jsonrpc":"2.0","id":"q1","method":"operation.get","params":{"operationId":"opCreate"}}
{"jsonrpc":"2.0","id":"q1","result":{"operation":{"operationId":"opCreate","method":"terminal.create","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:00:00.000Z","retainUntil":"2026-11-23T10:00:00.100Z","value":{"sessionId":"s1"}}}}
```

Client attaches s1 after sync. If lookup returns null after retention, old epoch
e1 cannot re-execute; reconcile session discovery and explicitly choose whether
to launch new work. Daemon restart with uncertain spawn records unknown, not
successful reattachment.

### Terminal input, takeover and interrupted reconstruction

For a compact reconstruction fixture, sSmall is an existing 1×1 terminal with
an all-black palette and empty screen. These are complete messages:

```json
{"jsonrpc":"2.0","id":"t0","method":"terminal.attach","params":{"sessionId":"sSmall"}}
{"jsonrpc":"2.0","id":"t0","result":{"attachmentId":"a1","checkpointId":"cp1","sequence":"40","mode":"checkpoint","historyGap":false,"control":{"generation":"8","holder":null,"leaseRemainingMs":0},"checkpoint":{"stream":7,"direction":"download","kind":"checkpoint","length":"3209","sha256":"1cfcfc28794cba04d16d6cf4b58390152e7540698804185fbb557435344360d8","owner":"a1"},"output":{"stream":8,"direction":"download","kind":"terminal","length":null,"sha256":null,"owner":"a1"},"features":["cells","scrollback","alternate-screen","cursor","palette","title","links","input-modes"],"limitations":["images","extended-keyboard","clipboard"]}}
{"jsonrpc":"2.0","id":"t0credit","method":"stream.credit","params":{"stream":7,"through":"3209"}}
{"jsonrpc":"2.0","id":"t0credit","result":{"through":"3209"}}
```

The checkpoint's binary payload is exactly the following one-line UTF-8 JSON,
without a trailing newline. Its length and SHA-256 match the descriptor above.
It is Screen data, not a JSON-RPC message:

```json
{"format":"screen-v1","size":{"cols":1,"rows":1},"primary":[{"wrapped":false,"cells":[{"text":" ","width":1,"foreground":"default","background":"default","flags":[],"link":null}]}],"alternate":[{"wrapped":false,"cells":[{"text":" ","width":1,"foreground":"default","background":"default","flags":[],"link":null}]}],"scrollback":[],"active":"primary","cursor":{"row":0,"col":0,"visible":true,"shape":"block","blink":false},"title":"","modes":{"applicationCursor":false,"applicationKeypad":false,"bracketedPaste":false,"focusEvents":false,"mouse":"off","mouseEncoding":"legacy"},"palette":["#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000"],"defaultForeground":"#ffffff","defaultBackground":"#000000"}
```

Daemon sends those bytes on stream 7 at offset zero with final flag 1. Client
verifies them, sends stream.finish with the descriptor digest and receives
`{"complete":true}` as its result. Stream 8 needs separate credit before updates.
An example output record body at sequence 41 is
`{"sequence":"41","changes":[{"type":"state","title":"shell"}]}`;
the binary stream prefixes that body's UTF-8 byte length as four big-endian bytes.

After verifying the checkpoint, client sends terminal.ready:

```json
{"jsonrpc":"2.0","id":"t1","method":"terminal.ready","params":{"attachmentId":"a1","checkpointId":"cp1","sequence":"40"}}
{"jsonrpc":"2.0","id":"t1","result":{"ready":true}}
{"jsonrpc":"2.0","id":"t2","method":"upload.open","params":{"purpose":"input","length":"1","sha256":"01ba4719c80b6fe911b091a7c05124b64eeece964e09c058ef8f9805daca546b"}}
{"jsonrpc":"2.0","id":"t2","result":{"uploadId":"u1","stream":{"stream":9,"direction":"upload","kind":"upload","length":"1","sha256":"01ba4719c80b6fe911b091a7c05124b64eeece964e09c058ef8f9805daca546b","owner":"u1"},"through":"1"}}
```

Client sends one binary message, hex:
`01 01 00 00 00 00 00 09 00 00 00 00 00 00 00 00 0a`.
Daemon verifies the newline byte and sends:

```json
{"jsonrpc":"2.0","method":"event.streamComplete","params":{"stream":9,"sha256":"01ba4719c80b6fe911b091a7c05124b64eeece964e09c058ef8f9805daca546b","length":"1"}}
{"jsonrpc":"2.0","id":"t3","method":"terminal.input","params":{"operationId":"opInput","operationEpoch":"e1","deadlineMs":1000,"attachmentId":"a1","expectedGeneration":"8","acquireIfFree":true,"uploadId":"u1"}}
{"jsonrpc":"2.0","id":"t3","result":{"operation":{"operationId":"opInput","method":"terminal.input","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:01:00.000Z","retainUntil":"2026-11-23T10:01:00.001Z","value":{"control":{"generation":"9","holder":"connA","leaseRemainingMs":4999},"deliveredBytes":"1"}}}}
```

B's deliberate input while A holds generation 9 conflicts. Explicit takeover
from a fully ready B attachment replaces A; A's resize is then rejected:

```json
{"jsonrpc":"2.0","id":"b1","method":"terminal.takeControl","params":{"operationId":"opTake","operationEpoch":"e1","deadlineMs":1000,"attachmentId":"bAttach","expectedGeneration":"9"}}
{"jsonrpc":"2.0","id":"b1","result":{"operation":{"operationId":"opTake","method":"terminal.takeControl","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:01:01.000Z","retainUntil":"2026-11-23T10:01:01.000Z","value":{"control":{"generation":"10","holder":"connB","leaseRemainingMs":5000}}}}}
{"jsonrpc":"2.0","id":"t4","method":"terminal.resize","params":{"operationId":"opSize","operationEpoch":"e1","deadlineMs":1000,"attachmentId":"a1","expectedGeneration":"9","size":{"cols":100,"rows":30}}}
{"jsonrpc":"2.0","id":"t4","error":{"code":-32005,"message":"Control changed before admission","data":{"kind":"conflict","retry":"resync","details":{"generation":"10","holder":"connB"}}}}
```

At B's exact lease deadline, expiry increments generation to 11 before any
acquisition check. Input expecting 10 fails; a fresh deliberate input at free
11 can acquire 12. If opInput's reply is lost, query it but never replay its
newline. PTY delivery does not prove that a command executed.

A reconnect sends resume cp1/40 only if it has that complete state. When history
is gone, attach offers cp2 and historyGap true. Loss halfway through cp2 discards
its partial staging, keeps cp1 stale and disables input. A second reconnect
again requests a complete checkpoint; it cannot claim cp2/its sequence. Full
stream verification and terminal.ready precede replacing display or sending
new deliberate input. No reconnect restores connA's old control.

### Equal hashes, offline edits and conditional reads

Example file bytes are exactly UTF-8 `abc`, length 3:
SHA-256 `ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad`.
The location is under registered root1; f1 identity is proven.

```json
{"jsonrpc":"2.0","id":"f1","method":"file.stat","params":{"file":{"workspaceId":"w1","fileId":"file1","location":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]}},"knownSha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}}
{"jsonrpc":"2.0","id":"f1","result":{"version":{"file":{"workspaceId":"w1","fileId":"file1","location":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]}},"revision":"rev2","length":"3","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","modifiedAt":null,"mediaType":"text/markdown","identity":"proven","consistency":"checked"},"hashMatches":true}}
```

A retained complete base avoids download/diff and binds to rev2. Local edits
remain edited. If bytes were evicted, read despite hashMatches. If B saved new
bytes while A was offline, stat gives hashMatches false; A reads rev2 for a
merge candidate. A direct writer changing it before the read yields:

```json
{"jsonrpc":"2.0","id":"f2","method":"file.read","params":{"file":{"workspaceId":"w1","fileId":"file1","location":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]}},"expectedRevision":"rev2","offset":"0","length":3}}
{"jsonrpc":"2.0","id":"f2","error":{"code":-32005,"message":"File changed","data":{"kind":"conflict","retry":"resync","details":{"revision":"rev3"}}}}
```

If the writer changes bytes during observation instead, detected instability
returns -32010 after at most two attempts, without publishing mixed-version
ranges as validated. An undetected in-place race remains within checked-read
limitations. A fresh stat/read at rev3 supplies remote bytes; A explicitly applies
an undoable merge, then explicitly saves against a freshly checked revision.
No merge or upload is triggered just by reconnecting.

### Save, conflict, unknown result and deletion

Assume uFile is a fully verified upload of `abc`, prepared after explicit Save:

```json
{"jsonrpc":"2.0","id":"f3","method":"file.save","params":{"operationId":"opSave","operationEpoch":"e1","deadlineMs":10000,"target":{"workspaceId":"w1","fileId":"file1","location":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]}},"mode":"replace","expectedRevision":"rev3","uploadId":"uFile","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","length":"3"}}
{"jsonrpc":"2.0","id":"f3","result":{"operation":{"operationId":"opSave","method":"file.save","state":"accepted","disposition":"none","acceptedAt":"2026-11-22T10:02:00.000Z","retainUntil":null}}}
```

A competing writer detected before publication produces this final notification:

```json
{"jsonrpc":"2.0","method":"event.operation","params":{"operation":{"operationId":"opSave","method":"file.save","state":"failed","disposition":"none","acceptedAt":"2026-11-22T10:02:00.000Z","retainUntil":"2026-11-23T10:02:00.010Z","error":{"code":-32005,"message":"Target changed before publication","data":{"kind":"conflict","retry":"resync","operationId":"opSave","details":{"revision":"rev4"}}}}}}
```

For a separately reconciled explicit save opSave2, successful completion is:

```json
{"jsonrpc":"2.0","method":"event.operation","params":{"operation":{"operationId":"opSave2","method":"file.save","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:03:00.000Z","retainUntil":"2026-11-23T10:03:00.010Z","value":{"version":{"file":{"workspaceId":"w1","fileId":"file1","location":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]}},"revision":"rev5","length":"3","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","modifiedAt":null,"mediaType":"text/markdown","identity":"proven","consistency":"checked"},"effect":"written"}}}}
```

Only the submitted generation is saved. If typing advanced, keep edit mode and
use submitted bytes as base. Otherwise enter preview, commit recovery transition,
then acknowledge operation recovery. A Save-and-close waits for this same proof.
After undo or matching external content, an explicit no-op save follows identical
checks and returns effect unchanged only after exact byte comparison.

If opSave2's notification/reply was lost, lookup after reconnect. If daemon crashed
between publication and journal commit, or the record expired:

```json
{"jsonrpc":"2.0","id":"q2","method":"operation.get","params":{"operationId":"opSave2"}}
{"jsonrpc":"2.0","id":"q2","result":{"operation":null}}
```

Null plus matching file hash is still unknown outcome. Keep recovery and reconcile;
expired epoch refuses replay. Direct-writer interference detected after publication
records unknown/partial with evidence rather than succeeded. Inspect retained
preimage/submitted recovery when available; no claim recovers an unobserved
external version lost in the final replacement race.

Deletion marks a preview or edited file deleted without clearing content. Complete
bytes become protected deletion recovery. Explicit Save and restore sends:

```json
{"jsonrpc":"2.0","id":"f4","method":"file.save","params":{"operationId":"opRestore","operationEpoch":"e2","deadlineMs":10000,"target":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]},"mode":"create","expectedRevision":null,"uploadId":"uRestore","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","length":"3"}}
```

Atomic no-replace fails conflict if an agent recreates notes.md first, even with
identical bytes. Keep restoration content. Success returns created and a new
file identity; only confirmed current-generation restoration returns to preview.
Unavailable bytes disable restore; Close explicitly releases deletion recovery,
whereas UI shutdown preserves it.

### Linked preview, expiry and refresh/edit race

For source `docs/guide.md` under a project scope, reference `images/a.png` resolves
to `docs/images/a.png`, not an image beside a local cache blob:

```json
{"jsonrpc":"2.0","id":"p1","method":"preview.resolve","params":{"scopeId":"scope1","source":{"workspaceId":"w1","fileId":"guide","location":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"docs"},{"encoding":"utf8","value":"guide.md"}]}},"reference":"images/a.png","purpose":"asset"}}
{"jsonrpc":"2.0","id":"p1","result":{"kind":"workspace","file":{"workspaceId":"w1","fileId":"image1","location":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"docs"},{"encoding":"utf8","value":"images"},{"encoding":"utf8","value":"a.png"}]}},"fragment":null}}
```

Broker stats and reads the asset with scopeId; an escaping symlink/encoded
traversal returns permissionDenied. `next.md#usage` navigates within scope and
records location/fragment; an HTTPS link is external, opened only by user action.
The renderer receives no credential or general filesystem handle.

Two open views reference image1. Closing one starts no asset TTL; closing the
last starts 30 minutes. Reopen at 20 minutes reuses retained matching bytes after
hash validation; disk quota may already have evicted them, requiring fetch.
Restore at 40 minutes expires bytes before opening, even if the remembered tab
was saved. Offline it shows unavailable, not an empty image. A crash uses the
last durable two-second heartbeat as release time; another live view can retain
its own reference. History remains available regardless of cached bytes.

A refresh begun at document generation 10 cannot replace the buffer after a local
edit advances it to 11, even if undo returns identical bytes. Its result becomes
a remote candidate; edited base/draft remain protected outside disposable budgets.
Mermaid rerenders only the current generation, with visible source fallback on
invalid syntax or resource limits. None of these client transitions mutate daemon
workspace state until explicit Save.

## Contract index

This index locates the R5 contracts; it is not an implementation acceptance claim.

| R5 contract | Normative sections |
| --- | --- |
| Identity and versions | [Types, identity and evolution](#types-identity-and-evolution) |
| Requests | [JSON-RPC profile, errors and operations](#json-rpc-profile-errors-and-operations) |
| State synchronization | [Snapshots, subscriptions and shared services](#snapshots-subscriptions-and-shared-services) |
| Terminal lifecycle | [Lifecycle and control](#lifecycle-and-control) |
| Terminal reconstruction | [Reconstruction and output](#reconstruction-and-output) |
| Shared state | [Snapshots, subscriptions and shared services](#snapshots-subscriptions-and-shared-services) |
| Files | [Files and conditional saves](#files-and-conditional-saves) |
| Preview resources | [Preview scopes, resources and caches](#preview-scopes-resources-and-caches) |
| Streams and resources | [Binary streams and bounded scheduling](#binary-streams-and-bounded-scheduling), [limits](#availability-and-resource-limits) |
| Workspace services | [Shared services](#snapshots-subscriptions-and-shared-services), [file observations](#observations-reads-and-watches) |
| Availability | [Connection state machine](#connection-state-machine), [availability](#availability-and-resource-limits) |
