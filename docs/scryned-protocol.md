# scryned application protocol

> Implemented protocol 0.4 reference and executable examples. Protocol 0.3
> (spec 021) implemented every change the
> [next coordinated contract](scryned-protocol-next.md) recorded; that document
> holds no implemented contract, and records the next accepted changes.
> Protocol 0.4 (spec 023) adds `file.archive`, the daemon's archive listings,
> and `file.preview`, its PDF, video and audio previews.

## Status and normative scope

This is the target contract for [spec 012](../specs/012-scryned-design-spec.md)
and the [daemon architecture](daemon-architecture.md), revised for the
[second opinion](../specs/012-scryned-design-second-opinion.md). It specifies
application protocol **0.4**, which `scryned` serves. All clients, including
`scry`, use these semantics. No Rust
types, serialization layouts or UI framework behavior are part of this contract.
Client-side editing, recovery and preview policy is in
[client editing](client-editing.md); this document defines what the daemon
offers and promises.

MUST, MUST NOT, SHOULD and MAY have the meanings in
[RFC 2119](https://www.rfc-editor.org/rfc/rfc2119.html) and
[RFC 8174](https://www.rfc-editor.org/rfc/rfc8174.html) when capitalized.
Unqualified requirements and field tables are normative. Examples illustrate
those rules; their short opaque IDs are valid identifiers, not security secrets.

| Layer | Standard behavior | Scryne-defined behavior |
| --- | --- | --- |
| Transport | [RFC 6455 WebSocket](https://www.rfc-editor.org/rfc/rfc6455.html): upgrade, framing, masking, fragmentation, control frames and close; optional [RFC 7692 permessage-deflate](https://www.rfc-editor.org/rfc/rfc7692.html) | WSS endpoint, subprotocol, message limits, application heartbeat and stream multiplexing |
| Control | [JSON-RPC 2.0](https://www.jsonrpc.org/specification): request/response/error envelopes, ID correlation, notifications and batch processing | Object parameters, string request IDs, methods, events, operation identities and bounded batches |
| Encoding | [RFC 8259 JSON](https://www.rfc-editor.org/rfc/rfc8259.html) and [RFC 4648 base encodings](https://www.rfc-editor.org/rfc/rfc4648.html) | Duplicate-key rejection, integer restrictions, opaque revisions and base64url for the rare non-Unicode file name |
| Content | [FIPS 180-4 SHA-256](https://csrc.nist.gov/pubs/fips/180-4/upd1/final) | Exact-byte hashing, revision binding and file race handling |
| Browser | [WebSocket API](https://websockets.spec.whatwg.org/) | First-message authentication; no custom-header or WebSocket ping API requirement |

Everything below the standard envelope/framing layer is a Scryne rule; neither
JSON-RPC nor WebSocket supplies persistence, exactly-once effects, terminal
reconstruction or filesystem compare-and-swap. Bulk bytes (terminal output,
terminal input, checkpoints, file content) travel in WebSocket binary frames,
never as base64 inside JSON; one connection carries both the text control
channel and the multiplexed binary streams.

## Client profiles

The daemon contract is the same for every client. A client declares which
profile it implements, and each conformance case names the profile it belongs
to. A profile is a floor, not a negotiated capability: the daemon neither
requires nor records it beyond `client.profile` in initialize.

| Profile | Must implement | Suitable for |
| --- | --- | --- |
| `light` | Initialize, heartbeat, state sync, terminal attach/ready/scrollback, input stream, take control, attention actions, `profile.list`, `terminal.create` by profile, `file.stat/read/list/archive/preview`, `git.status/diff` reads, operation lookup, and the light save: `file.save` in replace mode of a whole text file with its observed revision | `scry`, phone, first browser UI, the second-language conformance client |
| `editor` | Light plus the client editing state machine and recovery store, merge, deletion restore, project/root/session mutations, `file.locate`, search | Desktop clients |
| `preview` | Editor plus confined read scopes, disposable caches, sanitized Markdown, isolated HTML and Mermaid rendering | Desktop clients with rendering |

A light client keeps no draft, no recovery store and no cache, and may ignore
every row and event it does not render. It does keep a pending-save record:
before sending `file.save` it stores the operation ID, target, expected revision
and submitted bytes through its host storage adapter, and deletes the record
once the outcome is known (succeeded, failed, or reconciled after unknown). After
a restart it looks up each recorded operation before doing anything else with
that file. When the adapter refuses the record, the client still sends the save
and tells the user that its outcome will not survive a restart. On a light save
conflict it shows the user's text and the daemon's text side by side and the
user chooses one; it never merges. Text not yet submitted is lost if the client
stops. Mutations it does not implement are
simply not sent; the daemon does not reject a light client that calls an editor
method with a full-authority token.

## Types, identity and evolution

Notation `field: Type` means required; `field?: Type` means optional and absent
unless stated. `T|null` allows explicit null; optional does not imply nullable.
Arrays are ordered. Unknown request fields are rejected with `-32602` to catch
misspelled preconditions. Unknown response/event fields are ignored. Unknown
required enum values or event kinds invalidate that resource's synchronization;
they MUST NOT be treated as a default value. Extensions arrive in a later
protocol version, never as negotiated options. All strings are valid Unicode scalar sequences without unpaired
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
| `FileRef` | A `Location` that names a regular file; the alias marks fields where a directory is not accepted |
| `FileVersion` | `{file: FileRef, revision: Revision, length: U64, sha256: Digest, modifiedAt: Time\|null, mediaType: string, kind: "text"\|"binary"\|"image"\|"html"\|"media"\|"other", encodingHint: "utf8"\|"utf8-bom"\|"unknown", lineEndings: "lf"\|"crlf"\|"mixed"\|null, nativeId: string\|null, consistency: "checked"\|"snapshot"}` |
| `Mutation fields` | `operationId: Id, deadlineMs: Count`, required on every method marked as a mutation |
| `Page fields` | `cursor?: Id, limit?: Count` on paginated queries |

A Name is a single native component: reject empty, NUL, separators, `.` and `..`.
Decode before validation; reject wrong-platform raw names and malformed UTF-16
byte lengths. A Windows component cannot use `:`, drive syntax or alternate data
streams. The daemon determines native casing, aliases and normalization,
returning canonical locations without folding Unicode on the client. Roots are
registered native absolute directories (including Windows volumes/UNC roots),
not a claim that the whole host is a single portable tree. Native paths entered
by the user are resolved at the daemon by `root.add` or `file.locate`; their
display spelling is not identity.

For editing, a regular file's identity is its workspace location. `nativeId` is
an opaque inode/file-index token reported with every version; a change between
two observations of the same location means the file was replaced in place,
which is how agents, formatters, `git checkout` and most editors publish writes.
Continuity is advisory: it labels watch events and detects renames, and it never
blocks a save or demands reconciliation at an unchanged location. Saves are
protected by `expectedRevision`, which binds length, digest and checked metadata.
`kind`, `encodingHint` and `lineEndings` come from an 8 KiB sniff and are hints
for routing and preservation, not authority over content.

| Identity | Authority, scope and lifetime |
| --- | --- |
| Workspace | Daemon durable store; independent of route, process, hostname and UI window |
| Incarnation | New random daemon ID at every start; scopes revisions, cursors, streams, subscriptions and attachments |
| Credential | Durable, independent token ID; authenticates authority, not a client installation |
| Installation / instance | Client-generated persistent installation / one client run; descriptive, cannot reacquire control |
| Connection | Daemon-assigned per successful initialize; never survives transport loss |
| Project / root / profile / repository | Daemon durable IDs; roots and repositories are bound to native directories, profiles to daemon settings entries |
| Session | Daemon durable ID; a restarted process gets a new session ID; exit metadata can outlive output |
| File | Workspace location; native continuity is advisory and reported, never required for Save |
| Request | Client string ID unique for the entire connection; one response, no cross-connection retry meaning |
| Operation | Client-generated ID scoped to workspace; durable admission/outcome and deduplication rules below |
| Subscription / stream / attachment / scope | Daemon-assigned connection-local handles, never reused within that connection |
| Terminal checkpoint / output sequence | Daemon checkpoint ID and monotonically increasing U64 within a session incarnation |

The subprotocol is `scryne.rpc`. Client and daemon each implement one
application protocol version, and both its major and minor must match exactly,
including after major zero; this reference defines 0.4. There is no
supported-version list, highest-common-version selection, capability list or
vendor-extension negotiation. The programs' own build versions are not compared
and may differ while the protocol version matches. Changing the contract changes
the protocol version, and `scry`, the Scryne UI and `scryned` update together. A
mismatch returns `incompatible` with both protocol versions; clients show both
and an update instruction, and neither side downgrades or silently replaces a
daemon. Client-local configuration, scratches and recovery stay usable while a
workspace cannot connect. The 0.4 baseline includes operations, synchronization,
workspace services (projects, roots, profiles, attention, Git reads, search),
files, archive listings, PDF and media previews, scopes and the `terminal.screen-v1` encoding, which is an encoding name,
not a capability. `file.snapshot-v1`, `git.write-v1` and `terminal.clipboard-v1`
below name features deferred to a later protocol version: Git writes, stronger
coherent snapshot reads, terminal clipboard operations and vendor methods need a
defined future coordinated revision, never optional capability negotiation.
`unsupported` describes actual platform or adapter limits, not a missing
optional application capability. Terminal-emulator keyboard and graphics
detection and transport compression are separate from application
compatibility. No `rpc.*` method exists.

## Discovery, transport and authentication

### Routes and trust

The protected endpoint descriptor is JSON with `workspaceId`, `incarnation`,
`version: Version` (the one protocol version the daemon speaks; a client reads
it before the other fields, and a descriptor listing `versions` is protocol
0.2's), `url` (WSS URL ending `/rpc`) and
`spkiSha256: Digest` (hash of TLS public-key SubjectPublicKeyInfo DER). Default
paths keep daemon-owned files under `scryned`, separate from the Scryne
client's `scryne` directories. The document name `scryned-protocol.md` identifies
the daemon's service contract; every client uses it.

| Platform | Daemon settings file | Daemon state directory |
| --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/scryned/settings.toml`, default `~/.config/scryned/settings.toml` | `$XDG_STATE_HOME/scryned`, default `~/.local/state/scryned` |
| macOS | `$XDG_CONFIG_HOME/scryned/settings.toml`, default `~/.config/scryned/settings.toml` | `~/Library/Application Support/scryned` |
| Windows | `%APPDATA%\scryned\settings.toml` | `%LOCALAPPDATA%\scryned` |

The descriptor is `<daemon-state>/run/endpoint.json` on every platform. The
runtime directory remains within protected daemon state so discovery can outlive
a login session; it is not placed under `$XDG_RUNTIME_DIR`. Stale descriptors
still require lock/liveness checks and never authorize killing a process.
`SCRYNED_CONFIG` overrides the daemon settings file; `SCRYNED_STATE_DIR` overrides
its state directory; `SCRYNED_RUNTIME_DIR` overrides the descriptor's directory.
`SCRYNED_TEST_TRASH_DIR`, for tests only, makes a plain folder the daemon's
Trash instead of the platform's: an entry goes there under its own name, or
with `.2`, `.3` and so on after it, and a folder on another filesystem
cannot take one. The integration tests' worlds set it, so a daemon a test
starts never reaches the user's Trash.
Overrides must be absolute, nonempty paths and satisfy the same protection rules.
Unset/empty overrides use defaults; relative overrides are rejected. Ignore
relative XDG base-directory values and use the stated fallback. Clients and
`scry` use these daemon locations for local discovery; client settings overrides
do not redirect daemon storage.

Daemon settings cover listeners, allowed origins, resource limits, repository
discovery, launch profiles and host launch environment. The settings file is
TOML, and the daemon reads no other settings format. Every key is optional; a
field the table allows to be null is left out instead. Each value below is the
JSON shape `daemon.settings` reports; in the file an object is a table and a
list of objects an array of tables, so each launch profile is a
`[profiles.ID]` table:

| Key | Value |
| --- | --- |
| `listeners` | `[{address: string, certificateFile?: string, keyFile?: string}]`; `address` is `host:port`, port 0 picks a free one; default one loopback listener `127.0.0.1:0`. The first loopback listener is the descriptor's `url` |
| `allowedOrigins` | `[string]`, exact `scheme://host[:port]` browser origins; default none |
| `limits` | Table of limit-table keys to values; absent keys keep their defaults |
| `discovery` | `{depth?: Count, directories?: Count, ms?: Count, excludes?: [string]}` |
| `profiles` | Table of profile ID to the `profile` row value without presentation defaults, `origin` or `path` (the daemon sets those); order is the file's; default none. A profile with a catalog entry's ID replaces that [detected profile](#launch-profiles-and-sessions) whole |
| `profileDetection` | `{enabled?: boolean, exclude?: [Id]}`; default enabled with no exclusions; an excluded ID produces no detected profile |
| `env` | Table of variable name to value, applied to the captured login environment, in the file's order |
| `scrubEnv` | `[string]`, variables removed from it; default `["CLAUDECODE"]` |
| `git` | `{path?: string}`; an absolute path to the [Git program](#git) to run; default unset. A path that is not an executable file is refused |

```toml
# One loopback listener and one for the tailnet, with its own certificate.
allowedOrigins = ["https://desk.example.ts.net:8443"]
scrubEnv = ["CLAUDECODE"]

[[listeners]]
address = "127.0.0.1:0"

[[listeners]]
address = "100.64.0.7:7701"
certificateFile = "/home/me/tls/desk.crt"
keyFile = "/home/me/tls/desk.key"

[limits]
sessions = 64

[discovery]
depth = 3
excludes = ["node_modules"]

# Goose found on PATH is not an agent here.
[profileDetection]
exclude = ["goose"]

[profiles.shell]
name = "Shell"
kind = "shell"

[profiles.claude]
name = "Claude"
kind = "agent"
command = "claude"
agent = true
restore = "resume"
resumeLatest = "claude --continue"

[[profiles.claude.watch]]
pattern = "Do you want to proceed\\?"
status = "needsInput"

[env]
EDITOR = "vi"
```

A file the daemon refuses at start stops the start, and the error names the
file, then the line and column (one-based, the column counted in characters)
of the key the refusal concerns, or of the point where the TOML stopped
parsing.

A listener that names `certificateFile` and `keyFile` serves that PEM
certificate chain and private key, as `tailscale cert` writes them, instead of
the generated certificate; both are needed or neither. They are read at start
and again within five seconds of a change to either, so a renewal needs no
restart; a pair that does not match or load keeps the previous one served. They
must be owned by the daemon user, and the key file must pass the same protection
check as daemon state. A missing or unreadable file fails that listener visibly;
the other listeners still start. Its state holds workspace identity, projects,
roots, credential verifiers, the TLS key, operations, attention and terminal
history. Client settings, connection profiles, layout, preview caches and
protected drafts remain client-owned under `scryne` or the client's own
application namespace; client bearer tokens use its credential store. Neither
component rewrites the other's settings. Sharing daemon discovery metadata does
not merge the stores.

Descriptor, credential-store and key reads use opened-handle owner and parent
protection checks; Unix directories are 0700, files 0600; Windows uses the user's
SID and a protected DACL, rejecting reparse redirection. Unsafe storage fails
closed. The TLS private key is not a field in the descriptor. At first start the
daemon generates an ECDSA P-256 key and a self-signed certificate for its
listener names, valid ten years; `scryned tls rotate` replaces both and rewrites
the descriptor, after which every pinned client needs an explicit trust update.

| Adapter | Discovery and transport | Required trust |
| --- | --- | --- |
| Local native / `scry` | Protected descriptor; serialized on-demand or manual launcher; loopback WSS | Verify descriptor pin before sending a token; verify workspace in initialize |
| SSH | User-selected host and remote daemon user; remote `scry` descriptor over verified SSH; TCP forwarding or binary byte bridge, no PTY | SSH host verification plus endpoint pin/certificate and daemon token |
| Docker / Podman | Explicit existing container/user; one `exec` at login reads the descriptor and mints a token; traffic then uses the container's published WSS port when the profile names one, otherwise an exec byte bridge to its loopback endpoint; no PTY, no SSH | Container administration channel, endpoint trust and token; container lifecycle is independent of bridge |
| Private WSS / Tailscale | Explicit profile URL and expected workspace; a listener's `certificateFile` and `keyFile` name a certificate for the node name, such as `tailscale cert` issues | Trusted TLS or explicitly provisioned native pin; network ACLs do not authenticate RPC |
| Browser / phone | Direct private WSS with browser-trusted TLS; a same-machine browser needs a locally trusted certificate because it cannot use the native pin; phone native adapters are optional | Exact allowed application Origin and token; no public hosting or desktop helper required |
| Browser route helper | Explicit protected loopback WSS endpoint forwards the same application messages | Helper authenticates client, checks Origin and verifies onward endpoint; no durable session ownership or general command proxy |

Profiles bind route, expected workspace and endpoint trust. Workspace or key
mismatch requires explicit trust repair before credential forwarding. Every route
authenticates with the same token kind; there is no separate local bootstrap
mode. The first token on a host comes from the
[daemon token command](#daemon-token-command); remote `scry` mints or receives
an ordinary token on the daemon host and exports it through the protected
administration channel. A byte tunnel does not make a browser capable of raw SSH
or container exec. A terminating helper provisions an ordinary onward token and
has the same authority as a trusted client. No adapter changes application
semantics or silently installs/replaces a daemon. A Unix socket or named-pipe
listener with peer credentials is an optional implementation simplification for
the local route; it carries the same messages and tokens and is not required.

WSS is mandatory, loopback-only by default. A daemon setting adds other listen
addresses, such as the container interface behind a published port. The upgrade requests
`Sec-WebSocket-Protocol: scryne.rpc`; the server must select it. Reject other
paths/subprotocols before upgrading. Browser Origin is matched against an exact
configured scheme/host/port allowlist; wildcard and `null` are rejected. Absent
Origin is allowed for native clients but confers no authority. Cookies do not
authenticate commands. TLS, Origin and tokens are independent checks. Secrets
never appear in URLs, subprotocols, logs, command arguments or preview resources.
`permessage-deflate` MAY be negotiated; every size limit counts decompressed
bytes and the daemon bounds inflation before allocation.

### Connection state machine

| State | Allowed actions and next state |
| --- | --- |
| Connecting | Route/TLS/upgrade complete within 10 seconds per attempt; failure → disconnected |
| Unauthenticated | One `connection.initialize` request within 5 seconds of upgrade; no batches, streams or other work; failure → error then close 1008 |
| Initialized | Authenticate, then compare protocol versions; initialize response precedes events; synchronize required resources |
| Ready | Synced resource operations; heartbeat active; terminal input additionally requires a completed attachment |
| Stale | Missing event/output history, wake or transport loss disables dependent mutations/input until reconciled |
| Draining | Existing reads, attach, input, reconciliation and termination allowed; reject new processes, jobs, saves, folder, rename, copy and delete changes, and token issuance |
| Disconnected | Retain drafts and unknown outcomes; discard connection handles, reacquire no terminal ownership implicitly |

`connection.initialize` params:

| Field | Type / rule |
| --- | --- |
| `version` | The one Version the client speaks |
| `workspaceId` | Expected workspace Id |
| `client` | `{installationId: Id, instanceId: Id, name: string, version: string, kind: "native"\|"browser"\|"cli", profile: "light"\|"editor"\|"preview"}`, name/version ≤ 128 bytes |
| `auth` | `{kind: "token", secret: string}`; 32 random bytes as 43-character unpadded base64url |

Result: `{version: Version, workspaceId: Id,
incarnation: Id, connectionId: Id, credentialId: Id,
daemonVersion: string, platform: "linux"|"macos"|"windows",
state: "running"|"draining", limits: object}`. `limits` has every key in the
daemon limit table below. The daemon authenticates first, then compares
`version`, then decodes the rest strictly, so a client of any later shape still
learns both versions. Authentication failure reveals no workspace inventory and
no version. An authenticated initialize whose `version` differs gets
`incompatible` with `clientVersion` and `serverVersion` in `details`, then close
1008; one that lists `versions` (protocol 0.2's shape) reads as client 0.2. A
client that sends a later shape to a 0.2 daemon gets `-32602` before anything is
compared, and reads that, like a descriptor listing `versions`, as daemon 0.2.
An authenticated initialize naming another `workspaceId` gets `notFound` with
the daemon's `workspaceId` in `details`, then close 1008.
No request except initialize can appear before its successful response. A second
initialize is invalid state.

Both sides implement application heartbeat, including browsers. Client calls
`connection.ping {nonce: Id}` at most 10 seconds after the initialize result or
its last ping; result `{nonce: Id}` echoes it. No matching reply within 10
seconds makes the client close and reconcile. Daemon closes with 1008 after 30
seconds without a valid ping, counted from the initialize result.
Ordinary traffic does not substitute for pings. Native WebSocket Ping/Pong may
supplement, never replace, this rule. Close 1000 is normal, 1002 malformed binary
protocol, 1007 invalid UTF-8, 1008 policy/authentication, 1009 size limit and 1011
server fault. These are the daemon's codes; a client on the WebSocket API can
close only with 1000 or 3000–4999. A close reason is descriptive, never an
operation outcome. A refused upgrade, such as HTTP 429, reaches a WebSocket API
client only as a failed connection without its status or `Retry-After`; it
backs off as for any failed attempt.

Reconnect retries use jittered 1, 2, 4, 8, 16, then 30-second maximum delays;
reset after 30 seconds healthy. Trust/auth/version failures require intervention.
Wake closes stale connections and resynchronizes even if the OS reports a socket
open. Known disconnect/revocation releases all its leases immediately; silent loss
has the heartbeat bound and the independent five-second input lease.

### Credentials

Every token grants the daemon user's full authority, including issuance. There
are no scopes or roles. Installation IDs, labels and network membership are not
authorization. Use one token per device, so revoking one leaves the others
working.

| Method | Parameters | Result / effect |
| --- | --- | --- |
| `credential.issue` | Mutation fields; `label: string` (1..128 bytes) | Operation value `{credentialId: Id, secret: string, createdAt: Time}`; durable issuance before delivery |
| `credential.list` | Page fields | Rows `{credentialId, label, createdAt, revoked: boolean, source: "cli"\|"issued"}`; never secret/verifier |
| `credential.revoke` | Mutation fields; `credentialId: Id` | `{revoked: Id}`; revokes exactly that token; durable revocation, close associated connections and release control. A connection revoking its own token reads no further requests, receives the replies already in flight, this one included, then closes 1008 |

The daemon stores a one-way secret verifier, never recoverable token
secrets. Issue completes synchronously with a terminal operation response; it never
returns accepted/running. Its secret is delivered only in that initial successful
response; durable outcome/event/status substitutes `{credentialId,
createdAt, secretUnavailable: true}`. A lost issue response is resolved by
operation ID, revoking that credential, then explicit new issuance. Replays MUST
NOT issue another secret. Revoking a token never revokes another one. Revoked
tokens are retained as compact tombstones within credential admission limits.

Tokens have no automatic expiry. Delivery is authenticated and explicit; native
storage uses OS credentials or protected same-user files. Browser persistence is
opt-in in the trusted application origin; otherwise memory-only. Preview origins
have neither tokens nor recovery-store access. Revocation never rolls back
accepted side effects or deletes local drafts. Arbitrary code already executing
as this OS user is outside this security boundary.

### Daemon token command

The daemon binary mints the first token; no second authentication path exists.

| Command | Effect |
| --- | --- |
| `scryned token new --label <text>` | Creates a credential (`source: "cli"`) in the protected store and prints `credentialId` and the secret once on stdout, nothing else; exit status nonzero and no output on failure |
| `scryned token list` | Prints the same rows as `credential.list`, whatever the settings file holds |
| `scryned token revoke <credentialId>` / `scryned token revoke --all` | Revokes durably; `--all` is the recovery path when every token is lost; a settings file with an error does not stop it |

The command runs as the daemon's OS user, takes the credential-store lock, writes
atomically and exits; it does not need a running daemon. A running daemon watches
the store, reloads within five seconds of a change, and also reloads before
refusing any authentication miss, so a freshly minted token works immediately.
Connections authenticated by a token revoked at the command line close after the
reload. The developer copies the printed secret into `scry login <url-or-profile>`
or a client's connection profile, which stores it in that client's credential
store; from then on the client issues further tokens over the connection like
any other. The secret never appears in process arguments, the descriptor, logs
or settings.

## JSON-RPC profile, errors and operations

Each WebSocket text message contains one JSON-RPC object or batch array. Text
is UTF-8 without BOM; reject duplicate keys and excess nesting before dispatch,
as parse errors (`-32700`, `id: null`).
Requests have `jsonrpc: "2.0", id: Id, method: string, params: object`.
Responses have the same ID and exactly one of `result` or `error`. Parse errors
and unidentifiable invalid requests use `id: null`. A valid request with a bad
parameter uses its original ID. A client never reuses a request ID on a
connection. The daemon detects reuse among in-flight requests and the most
recent `requestIdHistory` completed ones; it keeps no other record of request
IDs.
The server never sends requests; its notifications use `event.*` methods.

A batch has 1..`batchItems` members; a larger one is answered with one
`-32600` error with `id: null` and executes nothing. A batch executes without atomicity or ordering guarantees,
and produces one response array after all request members finish their admission
or immediate query. Empty/invalid batches follow JSON-RPC invalid-request rules.
Clients MUST NOT batch dependent actions or initialize. Valid notifications have
no response, including errors. Client notification forms are unsupported and
have no side effects; only server events omit IDs. Each valid request member
counts against admission limits. IDs in a batch must be unique. Duplicate request
IDs, including reuse from an earlier message, close with 1008 before dispatch of
that message; earlier operations remain subject to outcome lookup. A malformed
member does not roll back valid members. Oversized messages are closed before
any member executes. Unknown methods return `-32601`; unknown notifications
are ignored. Invalid client notifications count toward rate limits.

### Error object

`{code: integer, message: string, data?: {kind: string, retry: string,
operationId?: Id, details?: object}}`. Message is diagnostic, ≤ 1024 bytes,
never parsed for policy. Application errors always supply `data`.

| Code | `kind` | Meaning / retry rule |
| --- | --- | --- |
| -32700 / -32600 / -32601 / -32602 / -32603 | None; standard errors carry no `data`, except `invalid` below | Parse / request / method / params / internal error; no automatic mutation retry on internal error |
| -32602 | `invalid` | Settings text `daemon.saveSettings` refuses; details a `SettingsError`; never retried as sent |
| -32001 | `unauthenticated` | No authority; reconnect after credential repair |
| -32002 | `incompatible` | Protocol version mismatch; details `{clientVersion, serverVersion}`; never retried, both programs need the same protocol version |
| -32003 | `invalidState` | Wrong lifecycle/attachment state; reconcile |
| -32004 | `notFound` | No resource; file deletion is only established by confirmed absent location |
| -32005 | `conflict` | Revision/control precondition failed; details gives current revision/holder when permitted |
| -32006 | `limit` | Admission/budget exceeded; details `{resource, limit, retryAfterMs?}` |
| -32007 | `deadline` | Deadline elapsed; query accepted operation; never infer rollback |
| -32008 | `cancelled` | Work stopped; operation disposition still applies |
| -32009 | `unknownOutcome` | Missing/uncertain durable evidence; reconcile, no blind mutation replay |
| -32010 | `unstable` | Detected filesystem mutation during observation; bounded fresh retry |
| -32011 | `historyLost` | Event/output/scrollback cursor unavailable; new snapshot/checkpoint |
| -32012 | `unsupported` | Known operation unavailable on the platform or adapter; explicit fallback |
| -32013 | `permissionDenied` | Filesystem or read-scope denial; never interpret as deletion |
| -32014 | `io` | Native I/O failure; details includes portable reason and optional native diagnostic |
| -32015 | `draining` | Daemon rejects new work; reconnect after explicit replacement |
| -32016 | `operationMismatch` | Same operation ID with different semantic arguments; never execute |

`retry` is `never`, `queryOperation`, `resync`, or `backoff`. `backoff` permits
only a new read/query attempt; it does not authorize mutation replay. Standard
internal errors or a lost connection after a mutation require operation lookup.

### Admission, completion and retention

Mutation methods carry `Mutation fields`: `operationId: Id, deadlineMs: Count`.
Deadline is relative to receipt. Ordinary mutations accept 1..`deadlineMaxMs`
(120 s); methods marked as jobs (`git.discover`, `search.text`, `file.copy`,
`file.rename`, `project.remove` with `sessions: "end"`) accept
1..`jobDeadlineMaxMs` (1 h). Queries default to
10000 ms and accept optional `deadlineMs` up to `deadlineMaxMs`. A deadline
bounds starting/continuing work, not an uninterruptible OS call or rollback.
Clients durably record a mutation's ID, arguments and submitted bytes before
transmission when recovery matters.

There is no admission epoch. An operation ID carries at least 128 random bits
and is never reused. Records live at least `operationRetentionMs`; a client that
still holds a pending operation older than that treats it as unknown outcome and
reconciles actual state instead of resending it, because an expired ID would be
admitted as new work. `operation.get` returning null therefore means unknown,
not unexecuted.

For retained operations, outcome lookup/deduplication precedes validation of
expired connection handles or current preconditions. Authentication still applies.
Daemon serializes admission by operation ID, comparing decoded semantic arguments
including method, preconditions and payload digest/length; object key order and
request ID are irrelevant, deadline remains part of the stored args. It reserves
resources and persists the operation before side effects. Admission failure with
no record guarantees this request caused no effects: an error response to a
mutation is such a failure unless it is `-32603` or its `retry` is
`queryOperation`; those, and a lost reply, need `operation.get`. Accepted mutations return
`{operation: Operation}`; immediate completion uses the same shape. A response
reporting `accepted` or `running` is not completion.

| `Operation` field | Type / rule |
| --- | --- |
| `operationId`, `method` | Id, string |
| `state` | `accepted`, `running`, `succeeded`, `failed`, `cancelled`, `unknown` |
| `disposition` | `none`, `committed`, `partial`, `unknown`; describes externally visible effects |
| `acceptedAt`, `retainUntil` | Time; retainUntil is at least 24 hours after terminal outcome, or null while active |
| `progress?` | `{done: Count, total: Count\|null, message: string}` on jobs; `operation.get` reports a running job's latest, and the terminal record keeps the last |
| `output?` | Stream descriptor for a job's streamed text output, announced in the accepted response |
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
the deduplication record. An operation that is unknown or has not finished
releases nothing and returns `false`. Only acknowledge after client recovery is
safe.
`operation.recovery {operationId, part: "preimage"|"submitted", credit?: U64}`
returns `{stream: Stream}` for retained save bytes, or notFound; access is
authenticated.

Retain terminal operation records and unacknowledged save recovery for 24 hours;
retain active records until settled. Do not evict early to admit new work. Reserve
preimage, submitted, staging and journal capacity before save admission. Full
storage refuses new mutations visibly. Restart preserves records, but interrupted
work lacking commit proof is unknown. Clock rollback/uncertain expiry extends
retention or refuses admission; never expires deduplication early. A client that
finds no record must reconcile actual state and ask for a new explicit action,
not silently generate a new ID. Pure reads, detach, stream controls, subscription
close, cancellation, focus reports, `git.refresh` and terminal input frames are
repeatable or unrepeatable by nature and do not create operation records.

## Binary streams and bounded scheduling

All terminal/file content uses WebSocket binary messages. One message is one
Scryne frame; WebSocket fragmentation does not change this boundary. Control
JSON never contains file, checkpoint or terminal bytes; the only base64 on the
wire is a non-Unicode file name.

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
"download"|"upload", kind: "file"|"upload"|"checkpoint"|"terminal"|"input"|"job",
length: U64|null, sha256: Digest|null, owner: Id}`. Owner is an upload,
attachment, operation or read handle. A response introducing it precedes its
data. Finite download descriptors give exact length and digest; unbounded
terminal, input and job streams have both null. Every byte offset is contiguous,
starting zero; wrong stream, direction, offset, flags or exceeding granted credit
closes with 1002.

Receiver calls `stream.credit {stream: Count, through: U64}`; result
`{through: U64}`. `through` is an absolute exclusive send offset, monotonic and
no more than the window, the `streamWindowBytes` limit, beyond the receiver's
consumed offset. Each
credit grant attests that at least max(0, through − window) bytes were consumed;
the sender uses that lower bound for outstanding-byte accounting. Granting more
than can be reserved is a receiver protocol violation. Downloads start with the
`credit` the opening request supplied (default zero) and then wait for client
credit. An upload stream's initial credit is the `through` of `upload.open`; an
input stream's is `terminalInputQueueBytes`, with no event. The daemon raises
both with `event.streamCredit {stream, through}` as it consumes. The daemon
sends no data on a download stream before the response that introduces it.
Neither side may send beyond credit; duplicate credit is harmless. Receivers
reserve memory/disk before granting credit. Credit never obliges a sender to
allocate that much memory at once.

A finite stream ends with final flag (possibly zero bytes). Receiver verifies
length/hash before `stream.finish {stream: Count, sha256: Digest}` returning
`{complete: true}` for downloads; daemon sends `event.streamComplete {stream,
sha256, length}` for uploads and marks them ready. Partial bytes are provisional.
Unbounded streams complete only on detach/end/operation completion, which sends
a final-flag frame (possibly zero bytes) when the stream is still open; they use
no digest or finish. `stream.cancel {stream}` returns `{cancelled: boolean}`; after
its reply no further data is sent for that stream. Earlier in-flight bytes are
discarded. `event.streamFailed {stream, error}` invalidates partial data.
Cancellation/loss never commits a partial file or checkpoint. All transfers are
connection-local; a reconnect opens a new stream, optionally a conditional file
range.

Control replies, credits, heartbeat and input frames have priority over bulk
output; use bounded queues and round-robin among streams within each class.
After at most four bulk frames, service waiting control/input. Accounting counts
encoded buffers, decoded objects, staging, checkpoint copies and socket queues;
sharing a blob may avoid duplicate storage but not per-consumer queue accounting.
No stream credit progress for 30 seconds cancels a bulk stream. A blocked control
queue for 10 seconds closes that client. Terminals keep running; a slow viewer
gets historyLost and a fresh checkpoint, never unlimited daemon backpressure.

`upload.open {purpose: "file", length: U64, sha256: Digest}` returns
`{uploadId: Id, stream: Stream, through: U64}`. Uploads expire 60 seconds after
completion if unused; an incomplete upload has a 30-second progress timeout.
Only the creating connection can consume one, once. Upload identity is a transport
handle, so mutation deduplication compares its verified digest/length, not its
number. A reconnect may re-upload bytes before retrying the same operation, but
MUST query its outcome first. Terminal input never uses uploads; it has its own
stream per attachment, defined under [input](#input-control-and-leases).

## Snapshots, subscriptions and shared services

The daemon owns shared project, root, profile, session, repository, status and
attention state. A `Row` is `{kind: string, id: Id, revision: Revision, value:
object}`. Row revisions change when their values change, including terminal
control/exit transitions. Terminal output alone uses output sequence, without
generating a shared row per cell. Core kinds and their values are defined under
[workspace services](#workspace-services). Names ≤ 256 bytes, messages ≤ 4096.
Reject mutations whose resulting serialized row exceeds pageBytes before side
effects; stored rows must remain individually pageable. UI focus/layout/undo/
drafts never enter these rows.

`state.subscribe {kinds: [string], resume?: {incarnation: Id, sequence: U64}}`
returns `{subscriptionId: Id, mode: "snapshot"|"resume", sequence: U64,
snapshotId?: Id}`. Sequence is a workspace-wide event journal counter within
the incarnation. Resume requires the same kinds/filter as the client's retained
state; changing filters requires a snapshot. A client cannot reuse a cursor
from another workspace or resource family. Without retained matching history
use snapshot mode, never silently drop a gap. The snapshot captures immutable
state at sequence S and queues events after S. `state.page {snapshotId,
cursor?: Id, limit?: Count}` returns `{rows: [Row], nextCursor: Id|null,
sequence: U64}`. First cursor is absent. Limit defaults to 100, maximum 200;
pages also obey byte limits, never split a row. Stable cursors expire after 60
seconds; expiry requires restarting the snapshot. No all-sessions response may
grow without bound.

After staging all pages, client calls `state.ready {subscriptionId, sequence}`
with S; result `{ready: true}` precedes queued `event.state {subscriptionId,
sequence: U64, changes: [{action: "put"|"remove", kind: string, id: Id,
row?: Row}]}`. Put includes the whole Row, remove omits it. Sequence increments
by one per journal event; filtered-empty events preserve its cursor. Clients
apply each event atomically and ignore already applied sequences. Resume starts
at the supplied sequence and also waits for state.ready. A missing sequence,
unknown mandatory kind or buffer overflow emits `event.resyncRequired
{subscriptionId, reason}` and stops delivery. Client retains a stale view until
a new complete snapshot can replace it atomically. `state.close {subscriptionId}`
returns `{closed: boolean}` and releases buffers. A connection must finish
initial `project`/`root`/`session`/`attention` sync before shared mutations and
terminal input; a light client may omit `repository` and `profile` until it shows them.
Read-only file discovery may run earlier.

Page fields for `credential.list`, `file.list`, `file.archive`, `host.listFolders`,
`git.status`, `git.log`, `profile.list` and future services are `cursor?: Id, limit?: Count`; response
`{items: [object], nextCursor: Id|null, snapshotId: Id, total?: Count}`. Cursors bind original
query/authority/incarnation; additional arguments cannot change between pages.
Same 60-second/200-item/byte rules apply. `total`, added in 0.2 without a
version change, is the whole list's item count on every page of a method that
says it gives one (`file.list`, `host.listFolders`); clients read its absence
as unknown. `file.archive` (0.4) gives `total` on every page.

## Workspace services

These are the ADE services: the daemon-owned work a client presents outside
the terminal. The daemon implements every method. `V` marks
methods that even a light client calls and presents;
others are editor methods. Every mutation here records an operation unless the
row says otherwise. Polling rates, walk budgets and concurrency are daemon
settings reported through `daemon.settings`, not client behavior.

### Rows

| Kind | Value |
| --- | --- |
| `project` | `{name: string, items: [{kind: "root", rootId: Id} \| {kind: "file", file: FileRef}], meta: Meta, createdAt: Time}`; item order is significant; roots may belong to several projects; the daemon never deletes a project implicitly |
| `root` | `{displayPath: string, platform: "unix"\|"windows", caseSensitive: boolean, exists: boolean, repositoryId: Id\|null}`; a registered native directory; `exists` false keeps the row with its projects visibly stale |
| `profile` | `{name: string, kind: "shell"\|"command"\|"program"\|"agent", command: string\|null, program: [string]\|null, shell: string\|null, agent: boolean, resume: string\|null, resumeFallback: string\|null, resumePick: string\|null, resumeLatest: string\|null, restore: "ask"\|"shell"\|"resume"\|"restart", monitor: boolean, watch: [WatchRule], icon: string\|null, label: string\|null, color: string\|null, area: string\|null, shiftEnter: boolean, origin: "settings"\|"detected", path: string\|null}`; read from daemon settings, or detected; `path` is the program a detected profile resolved to, null for a settings profile; the revision changes when a reload or detection changes the value; presentation fields ride along and clients may override them locally |
| `session` | `{projectId: Id\|null, profileId: Id\|null, argv: [string], cwd: Location, liveCwd: Location\|null, label: string\|null, title: string\|null, agentConversationId: string\|null, meta: Meta, state: "starting"\|"running"\|"ending"\|"exited"\|"lost", size: Size, control: Control, exit: object\|null, history: "available"\|"unavailable", startedAt: Time}`; `label` is the pinned user title, `title` the last reported one, `liveCwd` the directory of the last OSC 7 report naming this host, as a location under the closest root, and null while that directory is outside every root; a report naming another host is not this machine's directory and leaves the value as it was, so a client acting "here" acts on the last local directory |
| `attention` | `{sessionId: Id, status: "unknown"\|"working"\|"needsPermission"\|"needsInput"\|"needsAuth"\|"done"\|"error"\|"idle"\|"exited", source: "shell"\|"report"\|"inferred"\|"pattern"\|"bell"\|"command"\|"typing"\|"exit"\|"manual", unread: boolean, isAgent: boolean, app: string\|null, message: string\|null, since: Time, exit: object\|null}`; one row per session, persisted with its read/dismissed state across daemon restart |
| `repository` | `{rootId: Id, location: Location, head: string\|null, detached: boolean, upstream: string\|null, ahead: Count\|null, behind: Count\|null, localOnly: boolean, operation: "none"\|"merge"\|"rebase"\|"cherryPick"\|"revert"\|"bisect"\|"conflict", counts: {staged: Count, unstaged: Count, untracked: Count, conflicts: Count}, truncated: boolean, observedAt: Time, slow: boolean}` |

`WatchRule` is `{label: string|null, pattern: string, status:
"needsPermission"|"needsInput"|"needsAuth", until: string|null}`. `label` is at
most 128 bytes; `pattern` and `until` are at most 1024 bytes each, and a session
has at most 32 rules. Patterns use the
[Rust `regex` syntax](https://docs.rs/regex/1/regex/#syntax): no backreferences
or lookaround, Unicode-aware, compiled within 1 MiB per session; a rule that
does not compile refuses the mutation or settings entry that carries it with
`-32602`. The daemon matches against output lines, after removing escape
sequences and treating a `\r` without `\n` as overwriting the line. A line is
tested when its `\n` arrives and, while still partial, whenever the PTY has no
more output to read, because prompts end without a newline. Each line matches
at most once. A line the controlling client typed on after it started is never
tested. A match sets `status` with source `pattern` only while the session's
status is `unknown` or `idle`, no OSC 7501 report arrived in the last 30
minutes, and no other rule's status is held; it marks the row unread
unless the session is focused or a pattern already did so for the same status
in the last 30 seconds. The held status ends, restoring the status it
replaced, when the client types a line break or a line matches that same rule's
`until`.

### Roots and projects

| Method | Params | Result / effect |
| --- | --- | --- |
| `root.add` | Mutation fields; exactly one of `nativePath: string` (≤ 32768 bytes, explicit user-selected host path) or `location: Location` | `{row: Row}`; a `nativePath` of `~`, or starting `~/` (also `~\` on Windows), is the daemon user's home (`HOME`, else `USERPROFILE`), added in 0.2 without a version change; any other must be absolute; canonicalizes on the daemon, idempotent for the same directory; starts repository discovery under it |
| `root.remove` | Mutation fields; `rootId, expectedRevision` | `{removed: true}`; conflict while any project item references it; never touches disk |
| `project.put` | Mutation fields; `projectId: Id, expectedRevision: Revision\|null, value: project value` | `{row: Row}`; null creates only if absent; items are validated against roots and must be inside a root; revision conflict preserves the other client's changes |
| `project.remove` | Mutation fields (job when ending); `projectId, expectedRevision, sessions: "refuse"\|"orphan"\|"end", sessionIds?: [Id]` | `{removed: true}`; `refuse` conflicts while any session belongs to it; `orphan` moves them to `projectId: null`; `end` requires the confirmed session list and ends only those, as `daemon.stop` does |
| `session.move` | Mutation fields; `sessionId, expectedRevision, projectId: Id\|null` | `{row: Row}`; the only way a session changes project; `meta` never carries membership |
| `session.metadata` | Mutation fields; `sessionId, expectedRevision, meta: Meta` | `{row: Row}`; cannot mutate process/control/project through metadata |
| `file.list` (V) | `location: Location` plus Page fields | Immutable observed entries `{name: Name, kind: "file"\|"directory"\|"symlink"\|"other", hidden: boolean, ignored?: boolean, repositoryId?: Id, symlinkTarget?: Location, version?: FileVersion}` in name order; every page carries `total`, the folder's entry count; later mutations require fresh checks |
| `host.listFolders` (V) | `nativePath: string` (≤ 32768 bytes; absolute, or `~`-led as `root.add` takes it) plus Page fields | Items `{name: Name, hidden: boolean}` in name order: the folder's subfolders the daemon user can read, a link to a folder counted as one; every page carries `total`, how many there are; no file is listed and nothing is registered |

`ignored` (added in 0.2 without a version change; absent reads as false) is
true when the walk the name index makes leaves the entry out: its repository's
`.gitignore` rules, `.git/info/exclude` and the global excludes file, and
`.ignore` files, apply, an entry inside an ignored folder is ignored, and `.git`
itself never is. A folder reached through a link is judged on its own, as the
walk never follows links.

`host.listFolders` (added in 0.3) lists a folder anywhere on the daemon's host,
inside a root or not, so a client completes a folder the user types before
`root.add` registers it. A leading `~` is the daemon user's home, expanded as
`root.add` expands it; any other path must be absolute, or the request fails
-32602. A subfolder the daemon user cannot read is left out, as are files and
links to anything but a folder. `hidden` is true for a `.`-led name and, on
Windows, for the hidden attribute. A path that is missing, or that is a file,
returns `notFound` with `details.reason` `"missing"` or `"notAFolder"`; a
folder the daemon user cannot read returns `permissionDenied`. Pages bind the
listing: a cursor from before the folder changed returns `historyLost`.

```json
{"jsonrpc":"2.0","id":"f1","method":"host.listFolders","params":{"nativePath":"~/src","limit":2}}
{"jsonrpc":"2.0","id":"f1","result":{"items":[{"name":{"encoding":"utf8","value":".scratch"},"hidden":true},{"name":{"encoding":"utf8","value":"atlas"},"hidden":false}],"nextCursor":"c4f1d2a9b0e7c3f58-2","snapshotId":"c4f1d2a9b0e7c3f58","total":3}}
{"jsonrpc":"2.0","id":"f2","method":"host.listFolders","params":{"nativePath":"~/src","cursor":"c4f1d2a9b0e7c3f58-2"}}
{"jsonrpc":"2.0","id":"f2","result":{"items":[{"name":{"encoding":"utf8","value":"beacon"},"hidden":false}],"nextCursor":null,"snapshotId":"c4f1d2a9b0e7c3f58","total":3}}
{"jsonrpc":"2.0","id":"f3","method":"host.listFolders","params":{"nativePath":"/home/me/notes.md"}}
{"jsonrpc":"2.0","id":"f3","error":{"code":-32004,"message":"/home/me/notes.md is not a folder","data":{"kind":"notFound","retry":"never","details":{"reason":"notAFolder"}}}}
```

A session with `projectId: null` is orphaned, remains listed and can be moved;
"closing" a project in a client is presentation. Project rows reference roots,
not the paths under them; the daemon never prunes a project because its folders
vanished or its sessions ended.

### Launch profiles and sessions

Profiles live in daemon settings because they name programs that must exist in
the daemon's environment. The daemon captures a login-shell environment once per
start (`$SHELL -l -c env`; the PowerShell or `cmd` equivalent on Windows), applies
settings `env`, removes the configured scrub list (such as `CLAUDECODE`), and
uses the result for every launch together with `TERM`, `COLORTERM`,
`SCRYNE_SESSION_ID`, `SCRYNE_PROTOCOL` and `TERM_PROGRAM*`. A service-started
daemon therefore still gives agents `PATH`, `SSH_AUTH_SOCK` and locale.
`~` and `$VAR` in profiles expand in that environment, never the client's.

The daemon carries a catalog of known agents and shells, built in; nothing
downloads it. At start once the launch environment is captured, on every
applied settings reload and on `profile.detect`, it looks each catalog
command up by name on that environment's `PATH` (with `PATHEXT` on
Windows), never running a program, and lists each one found as a `profile`
row with `origin: "detected"` and `path` the program found. An entry's ID
is its command; Cursor CLI's `agent` is detected only when `cursor-agent`
is found too. The catalog's agents are Claude Code (`claude`), Codex
(`codex`), Antigravity CLI (`agy`), GitHub Copilot CLI (`copilot`), Cursor
CLI (`agent`), Amp (`amp`), Factory Droid (`droid`), DeepSeek Harness
(`dsh`), Qwen Code (`qwen`), Kimi Code CLI (`kimi`), AWS Kiro CLI
(`kiro-cli`), Kilo CLI (`kilo`), Cline CLI (`cline`), OpenCode
(`opencode`), Crush (`crush`), Goose (`goose`), Hermes Agent (`hermes`),
pi (`pi`) and Aider (`aider`); each carries the `resume*` and `restore`
values its CLI documents, or none. Its shells are `bash`, `zsh`, `fish`,
`nu`, `pwsh`, `powershell` and `cmd`. The login shell (the environment's
`SHELL` on Unix, else the daemon's; PowerShell on Windows) is listed once,
with ID `shell`, and not again under its catalog name.

`profile.list` gives the settings file's profiles in its order, then the
detected ones. A settings profile is listed whether or not its program is
found; one with a detected profile's ID replaces it whole, its fields never
merged. `profileDetection.exclude` removes a detected profile and
`profileDetection.enabled = false` removes them all. Detection never writes
the settings file; a wrong detection is corrected there. An agent the
catalog lacks is added as a settings profile marked as an agent. Until the
login environment is captured, `profile.list` holds only settings profiles;
detected rows follow through the journal.

```json
{"jsonrpc":"2.0","id":"p1","method":"profile.detect","params":{}}
{"jsonrpc":"2.0","method":"event.state","params":{"subscriptionId":"sub1","sequence":"51","changes":[{"action":"put","kind":"profile","id":"codex","row":{"kind":"profile","id":"codex","revision":"rv1c0d","value":{"name":"Codex","kind":"agent","command":"codex","program":null,"shell":null,"agent":true,"resume":null,"resumeFallback":"codex resume --last","resumePick":"codex resume","resumeLatest":"codex resume --last","restore":"resume","monitor":false,"watch":[],"icon":"agent","label":null,"color":null,"area":null,"shiftEnter":false,"origin":"detected","path":"/home/me/.local/bin/codex"}}}]}}
{"jsonrpc":"2.0","id":"p1","result":{"added":["codex"],"removed":[]}}
```
| Method | Params | Result / effect |
| --- | --- | --- |
| `profile.list` (V) | Page fields | `profile` rows |
| `profile.probe` | `{}` | `{available: [string]}`; this daemon answers `unsupported`: detection uses its own lookup on the captured `PATH`, and `profile.detect` asks for it again |
| `profile.detect` | `{}` | `{added: [Id], removed: [Id]}`; detects again now, waiting for the launch environment's capture; the detected profiles that appeared and went; rows update through the journal first |
| `terminal.create` (V) | Mutation fields; `projectId: Id\|null, cwd: Location, size: Size, meta: Meta`, exactly one of `profileId: Id` or `argv: [string]`; optional `env: object` (additions), `command: string\|null`, `watch: [WatchRule]`, `monitor: boolean`, `label: string\|null` | `{sessionId: Id}` after successful process launch; accepted/running while launching; failed/unknown if spawn cannot be proved; deduplicates by operation ID |
| `terminal.resume` | Mutation fields; `sessionId` (exited or lost), `mode: "resume"\|"restart"\|"shell"\|"auto"`, `projectId?: Id` | `{sessionId: Id}` of a new session; `auto` applies the profile's `restore`/`resume*` rules with the recorded `agentConversationId`, or without one `resumeFallback`, then `resumeLatest`; `restart` runs the recorded `argv` under the same profile, or none if that is gone, and types nothing; result details say which command line was typed; never reuses the old session ID |
| `terminal.rename` (V) | Mutation fields; `sessionId, expectedRevision, label: string\|null` | `{row: Row}`; null restores the automatic label |
| `terminal.clear` (V) | Mutation fields; `sessionId, expectedRevision` | `{cleared: true}`; resets the emulator and scrollback and issues a replacement checkpoint to every attachment |

A session is an agent exactly when its launch profile is marked as one (`agent`
true, or kind `agent`); a launch by `argv` is a shell. There is no agent flag on
`terminal.create` and no method that makes a running session an agent: an agent
starts from an agent profile through `terminal.create` or `terminal.resume`.

When `profileId` is given the daemon resolves shell, program and command to argv
in its environment, generates `agentConversationId` when the template uses
`{agent_session}`, substitutes `{cwd}` and `{session}`, and types `command`
followed by a carriage return after the first output and one second of quiet
(five seconds at most). A `command` with `argv` is typed the same way. Process
arguments/env combined are at most 64 KiB; ≤ 256 args/env entries each, strings
cannot contain NUL. Unavailable PTY, process, thread or descriptor capacity
returns limit/io without crashing the daemon. Nothing recreates a session by
itself; a client offers `terminal.resume` for an exited or lost one.

### Attention

The status machine the daemon already runs (in-band OSC 7501 reports, shell
command boundaries, bell, watch rules, `monitor` exit mapping, typing clears)
produces the `attention` row. Standard desktop notifications are reports too:
OSC 9 (iTerm2, Windows Terminal), OSC 777 `notify` (foot, Ghostty, rxvt) and
OSC 99 (kitty) set `needsInput` with source `report` and their text as the
message. OSC 9;4 is a progress report and sets `working`. Focus is reported, not inferred.
A process that exits on its own is `exited` with code 0, and `error` with
another code or a signal (a hang-up, interrupt or termination after the owner
typed excepted). A session a client ends with `terminal.end` is `exited` and
read, whatever its code or signal: the owner asked for it.

| Method | Params | Result / effect |
| --- | --- | --- |
| `attention.markRead` (V) | Mutation fields; `sessionId, expectedRevision` | `{row: Row}`; `unread: false`; status unchanged |
| `attention.dismiss` (V) | Mutation fields; `sessionId, expectedRevision` | `{row: Row}`; only `done`/`exited` → `idle` with source `manual`; conflict otherwise |
| `attention.clear` (V) | Mutation fields; `sessionId, expectedRevision` | `{row: Row}`; only `needs*`/`error` → `idle` with source `manual`; conflict otherwise |
| `attention.dismissAll` (V) | Mutation fields; `projectId?: Id, statuses: [string], expectedSequence: U64` | `{rows: Count}`; conflicts if any attention row changed after the client's journal sequence |
| `session.report` (V) | Mutation fields; `sessionId, state: "idle"\|"working"\|"blocked"\|"done"\|"error"\|"clear", kind?: "permission"\|"question"\|"auth", app?: string, id?: string, message?: string, title?: string` | `{row: Row}`; the OSC 7501 report as a method for hooks and `scry report`; the same record bounds apply (≤ 256 agent records per session) |
| `terminal.focus` (V) | `attachmentId: Id, focused: boolean`; no operation record | `{ok: true}`; drives the daemon's focus suppression and `monitor` "while elsewhere" rule; when the attachment holds control and `focusEvents` is on, writes the focus in/out sequence to the PTY |

A session is focused while at least one of its attachments, on any connection,
last reported `focused: true`. Detach, `event.terminalReset`, connection close
and credential revocation clear that attachment's report, so a client that
vanishes never leaves a session focused. A focused session does not become
unread, and it is read after one second of continuous focus. Reports that do
not change an attachment's state are ignored.

Expected revisions carry the observed state so a newer attention is never lost to
a stale click. In-band reports are display data: they never authorize input or
commands. Rows persist across daemon restart; `exited` rows follow the 24-hour
exit-history rule and are removed with `terminal.remove`. A session a restart
finds `lost` loses what its process was doing: a `working` or `needs*` row
becomes `unknown`, read, with source `exit`, no message and its `since` kept;
`done`, `error`, `exited` and `idle` rows are kept as they were.

### Git

The daemon resolves its Git program once at start and again on every settings
reload: the `git.path` setting; otherwise `git` (`git.exe`, or another
`PATHEXT` extension, on Windows) on the captured login environment's `PATH`;
otherwise on the daemon's own `PATH`. On macOS `/usr/bin/git` counts only when
`xcode-select -p` succeeds, so a daemon never raises the command-line tools'
installation dialog. Every Git run uses the resolved absolute path, and
`daemon.settings` reports it with the first line of its `git --version` output,
which runs once per resolution. With none resolved, every Git request returns
`unsupported` naming the places searched, and repository discovery waits until
a reload resolves one. A discovery or a run already under way keeps the program
it started with.

0.4 Git is read-only. Writes (stage, unstage, revert, commit, worktree add and
remove, fetch and push behind an allowlist) are the `git.write-v1` extension:
each method defined later follows the operation contract with `expectedRevision`
of the repository row, streamed command output, explicit `confirm: true` on
destructive actions, and `partial`/`unknown` on hook or lock failure. Worktree
creation is the first write the ADE needs; its schema is settled when that
extension is specified, not here.

The scenario that shapes `git.write-v1` is a project derived into worktrees: from
Project A the user chooses "Create Git worktree", the daemon adds a worktree on a
new branch for every repository A's roots belong to, maps each root to its
subpath inside the new worktree, creates Project B with those roots plus A's
non-Git roots, and records the lineage (source project, branch, root mapping).
"Finish worktree" is one job: per repository, merge the branch into its source
branch, remove the worktree and delete the branch; then `project.remove` with
`sessions: "end"`. It stops with B intact on a dirty worktree, uncommitted work
or a conflict, reporting per-repository outcomes. The current rows already
carry what this needs: `root.repositoryId`, `repository.location`, the project
item list and `git.worktrees`. The extension adds the write methods, a daemon
setting for worktree placement and default branch naming, and a lineage field
the daemon understands.

| Method | Params | Result / effect |
| --- | --- | --- |
| `git.discover` | Mutation fields (job); `rootId` | Operation; bounded breadth-first walk with the daemon's discovery settings (depth, directory budget, excludes, deadline), never following symlinks, stopping at a repository; creates/updates `repository` rows; `value: {found: Count, stoppedIn: Location\|null}` |
| `git.refresh` (V) | `repositoryId?: Id`; no operation record | `{queued: Count}`; re-observes one or all repositories |
| `git.status` (V) | `repositoryId`, Page fields, `filter?: "all"\|"staged"\|"unstaged"\|"untracked"\|"conflicts"` | Items `{path: Location, status: "modified"\|"added"\|"deleted"\|"renamed"\|"untracked"\|"conflict", staged: boolean, unstaged: boolean, from?: Location}`; pages bind the row revision; `truncated` past `gitStatusEntries` |
| `git.diff` (V) | `repositoryId, path: Location, target: "head"\|"index"\|"worktree"\|{range: {from: string, to: string}}, context?: Count, credit?: U64` | `{patch: Stream, binary: boolean, ignored: boolean, untracked: boolean}`; unified patch text; whole-file context when `context` is absent; deleted and renamed files supported |
| `git.log` (V) | `repositoryId, range?: string, path?: Location`, Page fields | Items `{oid: string, parents: [string], author: string, date: Time, subject: string}`; `HEAD --not --remotes` gives the unpushed set |
| `git.worktrees` (V) | `repositoryId` | `{worktrees: [{location: Location, head: string\|null, branch: string\|null, bare: boolean}]}` |

Status uses `git --no-optional-locks status --porcelain=v2 --branch -z` without
fsmonitor or index mutation. The daemon polls git-dir stamps every two seconds
and sweeps every sixty seconds while a subscription includes `repository`, and
every five minutes otherwise; it invalidates on known file and Git changes. Runs
are limited to `gitConcurrency`; a run past `gitSlowMs` sets `slow`; a run past
its deadline is killed and reported. Gitignored files never enter counts.

### Search

| Method | Params | Result / effect |
| --- | --- | --- |
| `search.names` (V) | `projectId?: Id, rootIds?: [Id], query: string (≤ 1024 bytes), limit?: Count (≤ 200)` | `{items: [{file: FileRef, score: Count}], truncated: boolean}`; daemon-side name index under roots with ignore rules; the Quick open source for unopened files |
| `search.text` | Mutation fields (job); `projectId?, rootIds?, query, regex: boolean, caseSensitive: boolean, includeGlobs?: [string], excludeGlobs?: [string], maxResults?: Count` | Operation with an `output` stream of newline-delimited JSON `{file: FileRef, line: Count, column: Count, text: string}`; cancellable; `partial` when `maxResults` is hit |

Results bind the revisions observed during the run and may be stale by the
time they render; opening a hit uses the ordinary stat/read path.

A root's name index is walked again when it is ten seconds old. A change the
daemon makes itself (`file.save` creating a file, `file.mkdir`, `file.rename`,
`file.copy`, `file.delete`) drops the index of every root holding the changed
entry or held by it, so the next `search.names` sees the change at once.
Files written outside the daemon, by an agent or an editor, appear once the
index is walked again.

### Daemon settings and environment

The daemon watches its settings file and reloads it within five seconds of a
change, as it does for its credential store. A reload parses and validates the
whole file before applying any of it. A valid file is applied: profiles,
discovery, the launch environment (captured again when `env` or `scrubEnv`
changed), and the [Git program](#git), resolved again. Listener certificate
files are watched the same way, whether or not the settings change. A change to
`listeners`, `allowedOrigins` or `limits` takes effect at the next start; until
then the effective settings keep the running values and `pendingRestart` names
the key. A listener started on port 0 whose address in the file names, on the
same host, the port it bound is unchanged. An invalid file leaves every running
setting in place and is reported as `error`. Either way `event.settingsChanged`
follows, so clients read the new state. A missing file is the defaults; a
`settings.jsonc` left beside a missing `settings.toml` is never read, and
`error` names it at line 1, column 1 until a `settings.toml` is written.

| Method | Params | Result / effect |
| --- | --- | --- |
| `daemon.settings` (V) | `{}` | `{settings: object, revision: Revision, error: SettingsError\|null, pendingRestart: [string], git: {path: string, version: string}\|null}`; effective daemon settings (listeners, origins, limits, discovery, profiles, profile detection, launch environment names, `git`) with secrets omitted; `error` is the last reload's refusal, cleared by a valid file; `pendingRestart` lists the settings keys whose file value waits for the next start; `git` is the [Git program](#git) the daemon resolved, its path and the first line of `git --version` (empty when it printed none), null when it found none; the reply waits for the daemon's first resolution; the revision changes with any of them |
| `daemon.settingsFile` (V) | `{}` | `{path: string, text: string, revision: Revision\|null}`; the file's native path on the daemon's host, its text and a revision that is the digest of its bytes; when the file is missing, `text` is a commented example of every key, which as given means the defaults, and `revision` is null |
| `daemon.saveSettings` (V) | Mutation fields; `text: string, expectedRevision: Revision\|null` | `{revision: Revision}`; null writes only if the file is absent; a stale revision returns `conflict` with the current revision (null when the file is missing); the text is parsed and validated before admission, and invalid text returns -32602 with `data.details` a `SettingsError`; neither failure changes the file or the running settings; valid text is written atomically (a staged file renamed over the file, or over the file a link names), applied as a reload is, and followed by `event.settingsChanged`; deduplicates by operation ID |
| `daemon.environment` | `{}` | `{variables: [string]}`; names only, so a client can show what agents inherit without revealing values |
| `event.settingsChanged` | `{revision: Revision}` | To every ready connection after a reload, valid or not, and after a save; `profile` rows update through the journal first; again when a reload's Git resolution finds another program |

`SettingsError` is `{message: string, line: Count, column: Count}`, one-based,
the column counted in characters. An invalid `daemon.saveSettings` is the one
-32602 error that carries `data` (`kind: "invalid"`, `retry: "never"`). The
settings file stays outside every registered root; clients reach it only
through these methods.

```json
{"jsonrpc":"2.0","id":"d1","method":"daemon.settingsFile","params":{}}
{"jsonrpc":"2.0","id":"d1","result":{"path":"/home/me/.config/scryned/settings.toml","text":"[limits]\nsessions = 64\n","revision":"sf5a1c"}}
{"jsonrpc":"2.0","id":"d2","method":"daemon.saveSettings","params":{"operationId":"opS1","deadlineMs":10000,"text":"[limits]\nsessions = 0\n","expectedRevision":"sf5a1c"}}
{"jsonrpc":"2.0","id":"d2","error":{"code":-32602,"message":"The settings are invalid: line 2, column 1: limit sessions must be positive","data":{"kind":"invalid","retry":"never","details":{"message":"limit sessions must be positive","line":2,"column":1}}}}
{"jsonrpc":"2.0","id":"d3","method":"daemon.saveSettings","params":{"operationId":"opS2","deadlineMs":10000,"text":"[limits]\nsessions = 32\n","expectedRevision":"sf5a1c"}}
{"jsonrpc":"2.0","id":"d3","result":{"operation":{"operationId":"opS2","method":"daemon.saveSettings","state":"succeeded","disposition":"committed","acceptedAt":"2026-12-11T10:00:00.000Z","retainUntil":"2026-12-12T10:00:00.000Z","value":{"revision":"sf9e02"}}}}
{"jsonrpc":"2.0","method":"event.settingsChanged","params":{"revision":"rv41d7"}}
{"jsonrpc":"2.0","id":"d4","method":"daemon.settings","params":{}}
{"jsonrpc":"2.0","id":"d4","result":{"settings":{"listeners":[{"address":"127.0.0.1:0"}],"allowedOrigins":[],"limits":{"sessions":64},"discovery":{},"profiles":{},"profileDetection":{"enabled":true,"exclude":[]},"env":[],"scrubEnv":["CLAUDECODE"],"git":{}},"revision":"rv41d7","error":null,"pendingRestart":["limits"],"git":{"path":"/usr/bin/git","version":"git version 2.43.0"}}}
```

The daemon applied the save, but a changed limit waits for the next start: the
effective `limits` keep the running value (only `sessions` is shown here) and
`pendingRestart` names the key.

## Terminals

### Lifecycle and control

`Control` is `{generation: U64, holder: Id|null, leaseRemainingMs: Count}`;
holder is a connectionId and remaining time is an observation, never permission
to bypass a server check. Exit is `{code: integer|null, signal: string|null,
endedAt: Time, reason: string}`. Lost means process continuity cannot be proved;
a new process never reuses a session identity. Creation, resume, rename and clear
are under [launch profiles](#launch-profiles-and-sessions).

| Method | Parameters beyond common fields | Result / transition |
| --- | --- | --- |
| `terminal.attach` (V) | `sessionId: Id, resume?: {incarnation: Id, checkpointId: Id, sequence: U64}, credit?: U64` | Attachment descriptor below; running or retained exited session; viewing never acquires control; `credit` is initial checkpoint credit |
| `terminal.ready` (V) | `attachmentId: Id, checkpointId: Id, sequence: U64` | `{ready: true}` only after complete reconstruction; enables input frames and live output |
| `terminal.scrollback` (V) | `attachmentId: Id, from: U64, limit: Count` (≤ 1000) | `{from: U64, rows: [RowData], base: U64, total: Count}`; rows older than `base` return historyLost |
| `terminal.detach` (V) | `attachmentId: Id` | `{detached: boolean}`; cancels its streams; releases that connection's control when its last session attachment closes; no process termination |
| `terminal.takeControl` (V) | Mutation fields; `attachmentId, expectedGeneration: U64, size?: Size` | `{control: Control}`; explicit user takeover, compare generation then replace holder atomically |
| `terminal.resize` (V) | Mutation fields; `attachmentId, expectedGeneration: U64\|null, size, pixels?: {width: Count, height: Count}` | `{size: Size, control: Control}`; a deliberate resize, admitted as [resize admission](#resize-admission-and-passive-views) defines: `null` acquires only a free terminal, a generation must be this connection's own; an accepted resize renews the five-second lease; `pixels` answers later pixel-size queries |
| `terminal.release` (V) | Mutation fields; `attachmentId, expectedGeneration` | `{control: Control}`; conditional release; stale generation conflicts |
| `terminal.end` | Mutation fields; `sessionId, expectedRevision: Revision, force: boolean` | `{sessionId}` once process termination is confirmed; graceful request waits up to deadline, force is explicit; exit event publishes actual result |
| `terminal.remove` | Mutation fields; `sessionId, expectedRevision` | `{removed: true}` for exited/lost session only; explicit deletion of metadata/history/attention |

Terminal exit closes live output after final model updates, keeps exit/attention
rows and retains final reconstruction for 24 hours under a 1 GiB workspace budget.
Evict oldest exited histories first; leave `history: "unavailable"`. Failed
persistence has the same visible marker. Dismissing resolved exit attention may
release resolved exit metadata; never clear newer attention. Daemon crash,
reboot or container stop does not promise live process survival.

### Input, control and leases

Input is a binary stream, not a request. Every attachment receives an `input`
upload stream in its descriptor with an initial credit of
`terminalInputQueueBytes`. The client writes the bytes the user typed or pasted
into that terminal as data frames on it, in order, in frames of at most
`terminalInputBytes` payload. There is no base64, no upload handshake and no
round trip before the PTY sees a key.

Credit on the input stream is flow control only. The daemon returns credit with
`event.streamCredit` when it has consumed a frame, whether it wrote the bytes or
refused them, so refusals never exhaust the window. What happened to the bytes is
reported separately, and every byte the daemon received is reported exactly once:

| Event | Meaning |
| --- | --- |
| `event.inputDelivered {attachmentId: Id, offset: U64, length: Count}` | Bytes `offset..offset+length` of the input stream were written to the PTY |
| `event.inputRefused {attachmentId: Id, offset: U64, length: Count, reason: "notReady"\|"held"\|"limit"\|"io", control?: Control}` | Those bytes never reached the PTY; `control` accompanies `held` |

Outcome events for one input stream are sent in offset order and cover its bytes
without gaps or overlap. The daemon MAY merge adjacent delivered ranges into one
`event.inputDelivered`, holding it at most `inputCreditCoalesceMs`; it never
merges delivered with refused bytes. The outcome events for consumed bytes are
sent before the `event.streamCredit` that returns their credit. A PTY short
write reports the written prefix delivered and the rest refused with
`io`.

Admission is per frame, serialized with expiry, acquisition and takeover on the
daemon monotonic clock:

| Terminal state at frame receipt | Effect |
| --- | --- |
| Attachment not ready | Refuse: `event.inputRefused {attachmentId, offset, length, reason: "notReady"}` |
| Free (no holder, or holder's lease expired) and frame nonempty | Acquire control for this connection: increment generation, holder = this connection, five-second lease; then write |
| Held by this connection | Write; extend the lease to five seconds after admission |
| Held by another connection | Refuse with `reason: "held"` and the current `control`; nothing reaches the PTY; the client presents Take control |
| Frame larger than `terminalInputBytes` | Refuse with `reason: "limit"`; nothing reaches the PTY |
| PTY write error or short write | `event.inputDelivered` for any written prefix, `event.inputRefused {reason: "io"}` for the remainder, then `event.streamFailed` on the input stream; the session row moves to `exited` or `lost` |

Refused frames are certain non-delivery: the client discards them with a visible
notice and does not resend automatically. Expiry increments the generation; a
frame arriving after expiry from the former holder simply acquires again if the
terminal is still free, so a pause longer than five seconds costs nothing but a
generation. Takeover increments generation and grants five seconds even without
input; the previous holder's in-flight frames are refused as `held`. A
deliberate resize acquires and renews as [resize admission](#resize-admission-and-passive-views)
defines. Attach, view, scrollback, focus and heartbeat neither acquire nor
extend. Release,
expiry, detach, disconnect and revocation increment generation. Bytes already
admitted before a takeover may still reach the PTY; takeover does not retract
them. No connected controllers means every terminal is free. Bracketed paste,
mouse and key encoding are the client's job using `modes` in the checkpoint.

A connection loss or `event.terminalReset` ends the input stream. Bytes sent but
reported neither delivered nor refused are uncertain and are never resent; the
client shows that uncertainty, since PTY delivery is not proof of command
execution anyway.

### Resize admission and passive views

`terminal.resize` is serialized with expiry, acquisition and takeover on the
daemon's monotonic clock, as input frames are:

| Order | Check | Outcome |
| --- | --- | --- |
| 1 | The holder's lease has passed | Expiry first: the terminal is free and the generation increments |
| 2 | The attachment is not ready, the session has exited, or `null` comes from a connection that has not synchronized its state | `invalidState`; nothing is acquired and the size is unchanged |
| 3 | The size does not fit `terminalStateBytes` | `limit` with `details.resource`; nothing is acquired |
| 4 | `expectedGeneration: null` and the terminal is free | Admitted: the generation increments and this connection holds it |
| 5 | A generation that matches, with this connection the holder | Admitted |
| 6 | Anything else | `conflict` with `details.control`, the control as it stands; size and control are unchanged |

An admitted resize applies the size, which replaces every attachment's
checkpoint (`event.terminalReset` with `resize`), then sets the lease to five
seconds after admission and returns the size with the control it left. A
repeated operation ID returns the stored outcome and neither resizes again nor
renews the lease. An ordinary resize never takes control from another holder;
only `terminal.takeControl` does.

A client sends a resize only for a deliberate act: the user resizing its window
or a divider, or Fit. If the lease lapsed while that resize was in flight, the
refusal's control shows the terminal free, and the client may send `null` once
while that same act is in progress. A refusal by another holder offers Take
control; the refused size is not kept and never retried when control frees.
Attach, reconnect, focus, a new size from the daemon and layout changes the user
did not make send no resize. Each client has one view per session and other
clients may watch it: a viewer anchors the canonical screen at its upper left,
pads spare space with background and scrolls overflow, without reflowing it.
Definitely-unsent client-held input is bounded by `clientHeldInputBytes` and
discarded with a visible notice on connection, checkpoint or control
invalidation. New input may acquire a free terminal only after synchronization
and a complete checkpoint; reconnect alone cannot.

### Reconstruction and output

The daemon parses PTY output and owns canonical terminal state. `screen-v1`
transmits presentation state rather than replaying arbitrary escape bytes into
a client-specific parser, which is what lets a light client be small. Clients
encode deliberate keys/paste using the modes in that state. Unsupported
protocols are reported; the wire has no Rust terminal engine snapshot. The
[xterm control reference](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html)
is background for the mode names, not a serialized-state definition.

Attachment result is `{attachmentId: Id, checkpointId: Id, sequence: U64,
mode: "checkpoint"|"resume", historyGap: boolean, control: Control,
checkpoint?: Stream, output: Stream, input: Stream, features: [string],
limitations: [string]}`. Checkpoint mode captures state after output sequence S;
output is announced but withheld until terminal.ready at S. Resume is permitted
only when the client retains the complete state for checkpointId/sequence and all
subsequent updates remain in history. Otherwise return checkpoint mode and
historyGap true. Partial checkpoint bytes never qualify for resume. Attach itself
returns invalidState when final history is unavailable; the session row remains
discoverable.

Checkpoint stream is UTF-8 JSON `Screen`, with the finite stream digest/length.
The daemon snapshots atomically relative to output changes. Rows are encoded as
attribute runs so an ordinary row costs tens of bytes, not kilobytes; cells keep
explicit geometry so clients need not agree on Unicode width tables.

| `Screen` field | Schema and semantics |
| --- | --- |
| `format`, `size` | Literal `screen-v1`, Size |
| `primary`, `alternate` | Arrays of exactly size.rows RowData objects |
| `scrollback` | `{base: U64, total: Count, rows: [RowData]}`; `rows` are the newest rows, at most `checkpointScrollbackRows`; absolute index of `rows[0]` is `base + total − rows.length`; older rows are fetched with `terminal.scrollback` |
| `active` | `primary` or `alternate` |
| `cursor` | `{row: Count, col: Count, visible: boolean, shape: "block"\|"underline"\|"bar", blink: boolean}`, zero-based in active screen |
| `title` | string ≤ 4096 bytes, plain text |
| `modes` | `{applicationCursor: boolean, applicationKeypad: boolean, bracketedPaste: boolean, focusEvents: boolean, mouse: "off"\|"x10"\|"button"\|"drag"\|"any", mouseEncoding: "legacy"\|"utf8"\|"sgr"\|"urxvt"}` |
| `palette` | Exactly 256 `#rrggbb` strings; `defaultForeground`, `defaultBackground` are separate `#rrggbb` Screen fields |

`RowData` is `{wrapped?: boolean, runs: [Run]}`; absent `wrapped` is false.
`Run` is `{n: Count, text?: string, width?: 2, fg?: Color, bg?: Color,
flags?: Count, link?: string}` and covers `n` consecutive cells sharing every
attribute. The sum over a row of `n × width` (width defaults to 1) equals
size.cols. Absent `text` means `n` blank cells (a space each). With `n > 1`,
`text` holds exactly `n` Unicode scalar values, one per cell. A cell whose text
is a multi-scalar cluster is its own run with `n: 1`; text ≤ 256 UTF-8 bytes per
cell, and a wider cluster renders a replacement and reports a limitation.
`width: 2` cells occupy two columns each; the second column is not encoded and a
wide cell cannot start in the last column. Color is a palette Count 0..255 or
`#rrggbb`; absent means default. `flags` is a bit set: bold 1, dim 2, italic 4,
underline 8, doubleUnderline 16, blink 32, inverse 64, hidden 128, strike 256;
absent is 0. Link ≤ 2048 bytes; links require explicit safe navigation, never
command execution. Scrollback rows use current width; resize reformats them
daemon-side. Cursor position, wrap flags, palette and alternate screen are part
of reconstruction. A plain 200-column prompt row is about 50 bytes; a fully
colored 250-column row about 12 KiB; a 1×1 fixture is 3 KiB of which the
palette is most.

Output stream is repeated `4-byte big-endian length + UTF-8 JSON Update` records,
records may span binary frames. Update length ≤ `terminalUpdateBytes`, reserved
before decode. `Update` is `{sequence: U64, changes: [Change]}`. Allowed Change
objects:

| `type` | Remaining fields and effect |
| --- | --- |
| `row` | `screen: "primary"\|"alternate", index: Count, row: RowData`; replace row |
| `scrollback` | `drop: Count, append: [RowData]`; drop oldest then append; `base += drop`, `total += append.length − drop` |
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
Missing sequence/digest mismatch has the same reset path, with input disabled.

Baseline features are `cells`, `scrollback`, `alternate-screen`, `cursor`,
`palette`, `title`, `links`, `input-modes`, `color-queries`, `focus-events`.
The daemon answers OSC 4/10/11 colour queries from its palette and CSI 14/16/18 t
size queries from the holder's last `pixels` report (zero when unknown), so TUIs
pick themes without a client round trip. OSC 52 clipboard is a limitation in
0.4; `terminal.clipboard-v1` would deliver clipboard writes to the holder as an
event and never read. Images/sixel, kitty graphics/keyboard, arbitrary OSC
effects and terminal-engine internal state are not promised. Limitations
identifies these plus observed unsupported sequences; unsafe OSC commands never
execute in the client. Unknown output features require an extension, not
silently interpreted raw escape data. Bounds include live canonical state,
pending snapshots and per-client copies; if required state cannot fit, show
resource-limit/history-gap, trim oldest scrollback first and reject new
attachments/sizes rather than silently corrupt reconstruction.

## Files and conditional saves

### Observations, reads and watches

| Method | Parameters | Result |
| --- | --- | --- |
| `file.locate` | Exactly one of `location: Location` or `nativePath: string` (≤ 32768 bytes, explicit user-selected host path) | `{file: FileRef, version: FileVersion\|null, rootAdded: boolean}`; registers the parent as a standalone root when no root contains it |
| `file.stat` (V) | `file: FileRef, knownSha256?: Digest` | `{version: FileVersion, hashMatches: boolean\|null}`; null if no known digest; complete fresh observation, not watcher/mtime-only |
| `file.read` (V) | `file: FileRef, expectedRevision: Revision, offset: U64, length: Count, scopeId?: Id, credit?: U64` | `{version: FileVersion, offset: U64, length: Count, stream: Stream}`; length 0..4 MiB within EOF; stream digest describes range bytes, version digest describes whole file; `credit` is initial download credit |
| `file.archive` (V) | `file: FileRef, expectedRevision?: Revision` plus Page fields | `{version: FileVersion, items: [ArchiveEntry], nextCursor: Id\|null, snapshotId: Id, total: Count, truncated: boolean}`; the archive's entries in archive order, read on the daemon; added in 0.4 |
| `file.preview` (V) | `file: FileRef, expectedRevision?: Revision, width: Count, height: Count, credit?: U64`; `width` and `height` 1..4096 pixels | `{version: FileVersion, details: PreviewDetails, image?: Stream}`; a PDF's first page, a video's frame or an audio file's details, made on the daemon to fit `width` by `height`; `image` is a PNG; `credit` is initial download credit; added in 0.4 |
| `file.watch` (V) | `locations: [Location]` (1..200), files or directories | `{subscriptionId: Id, sequence: "0"}`; revalidate after registration to close initial read/watch race |
| `file.unwatch` (V) | `subscriptionId: Id` | `{closed: boolean}` |
| `file.mkdir` | Mutation fields; `location: Location` | `{location: Location, effect: "created"\|"unchanged"}`; creates the folder and any missing parents; an existing folder is `unchanged`; an existing entry of another kind there or on the way conflicts |
| `file.rename` | Mutation fields (job); `location: Location, to: Location, expectedRevision?: Revision, replace?: boolean, replaceRevision?: Revision` | `{location: Location, effect: "renamed"\|"unchanged", replaced: boolean}`; renames or moves a file, folder or link within the workspace, atomically within one filesystem and never replacing; across filesystems it copies, then deletes the source; `replaceRevision` only with `replace: true` |
| `file.copy` | Mutation fields (job); `location: Location, to: Location, expectedRevision?: Revision, replace?: boolean, replaceRevision?: Revision` | `{location: Location, replaced: boolean, skipped: [Location]}`; copies a file, a link, or a folder and everything in it, never replacing; cancellable, with progress; `replaceRevision` only with `replace: true` |
| `file.delete` | Mutation fields; `location: Location, expectedRevision?: Revision, permanent?: boolean` | `{location: Location, effect: "trashed"\|"deleted"}`; moves the entry to the platform Trash, or with `permanent: true` deletes it and everything in it |

Folder, rename, copy and delete changes record operations like any mutation: they
deduplicate by operation ID, a lost reply needs `operation.get`, and an OS
effect without proof of what it did, such as a rename or Trash call that
fails after the entry left, is `unknown`. Each location's parent is resolved
and must lie inside a registered root, else `unsupported`; a root itself is
never renamed, moved or deleted (`-32602`), and `to` must be in the same
workspace. A final link is renamed, trashed or deleted as a link and never
followed. A regular file named as `location` carries `expectedRevision`, and
one at another revision, or without one, conflicts with the current revision
in `details` and changes nothing; a folder carries none, and a link may carry
the revision of the file it reaches. Writers of a name take the same writer
lock saves take.

`file.rename` and `file.copy` never replace: a destination that exists,
including a dangling link, conflicts with `details: {location, kind}` naming
it and both entries stay as they were. With `replace: true` the existing
destination, checked against `replaceRevision` when it is a regular file,
goes to Trash before the operation publishes, so a later failure leaves
disposition `partial`; a destination that holds the source cannot be
replaced (`-32602`), and a folder cannot move or be copied into itself
(`-32602`). A rename whose destination is the same entry under the volume's
case rules only changes the spelling and is not a conflict; the same
spelling is `unchanged`.

`file.copy` is a job. It walks the source first, never following a link,
then copies each entry into a hidden staged entry beside the destination:
folders are created, files are written with their permissions as they are
read and hashed, and links are made as links with the same target text (on
Windows that needs the privilege or developer mode links need). An entry
that is neither a file, a folder nor a link is skipped and listed in
`skipped`; a source that is one is `unsupported`. Each file's stamp is taken
before and after it is read: a file that changes while it is copied
conflicts, with its location in `details`. The staged copy is published at
the destination without replacing anything; an entry that appeared there
conflicts. Cancellation, the deadline or a failure before publication
removes the staged copy, so the disposition is `none` unless `replace`
already sent the destination to Trash; a copy that could not be removed
leaves `partial` and the error says so. `progress.done` and `progress.total`
count kibibytes, rounded up, and `progress.message` gives the entries and
bytes copied.

A rename the filesystem refuses as crossing filesystems moves through the
same engine: the entry is copied beside its destination, keeping each
file's modification time, and each copied file is read again and its
SHA-256 compared with what was read from the source. Before publication the
source is walked again and must be exactly what was copied, each file at
the stamp it was read at, and a file source still at `expectedRevision`;
otherwise it conflicts. A source holding an entry that is not a file,
folder or link is `unsupported`, naming it. Any failure or stop before
publication removes the copy and keeps the source. Once the copy is
published, an existing destination having gone to Trash first, the source
is deleted permanently and the move completes rather than stopping; a
deletion that fails leaves the operation `failed` with disposition
`partial`, the copy complete and some or all of the source still there. The Trash is the freedesktop Trash on Linux (the home
Trash, or `$topdir/.Trash-$uid` for another mount; no desktop session
needed), the macOS Trash through `NSFileManager`, and the Windows Recycle Bin.
Where it cannot take the entry, a delete or replace fails `unsupported` and
changes nothing; `permanent: true` deletes instead. The daemon does not list
or restore items in the Trash.

File watches send `event.file {subscriptionId, sequence: U64, changes:
[{location: Location, kind: "changed"|"replaced"|"deleted"|"renamed"|
"childAdded"|"childRemoved"|"childRenamed"|"unknown", to?: Location,
nativeId?: string}]}`. Sequences start at 1 and increment per subscription.
`changed` is an in-place write; `replaced` is a new native file at the same
location, which clients treat exactly like `changed` for reload and merge
purposes. `renamed` carries `to` when the watcher observed the rename pair or
the native ID reappeared elsewhere; the client follows it. A location whose
entry, or a folder holding it, the daemon renamed reports `renamed` with `to`
and the entry's `nativeId` once that identity is found at the new path; after
a move across filesystems, whose copy has a new identity, once an entry is
found there, with the `nativeId` the location held. `deleted` requires
confirmed absence at the location; permission errors are `unknown`, never
deleted. Directory watches report child kinds with the child's location.
Watcher overflow sends
event.resyncRequired and stops the subscription. Watches are hints, not complete
history or proof of current content; re-stat on reconnect, wake, gap and before
saving.

SHA-256 covers exact stored bytes including BOM, line endings and final newline,
without text decoding, Unicode normalization or compression. Hashes are lowercase
hex. A revision binds location, checked native metadata, length and observed
content digest within the incarnation. Stable repeated observations may reuse a
revision; clients rely only on equality, never timestamps for concurrency.

The daemon opens the location, observes metadata before/after reading, hashes
exactly the bytes staged, and rechecks before publishing FileVersion. Use at
most two attempts per request and its deadline. Detected change returns unstable
with no authoritative version; partial streams are discarded. Revisions are
minted only after observation.

A `file.read` hashes the whole file at most once. When `expectedRevision` is not
one the daemon minted from a whole-file observation in this incarnation, it
observes and hashes the file, and conflicts unless the result equals
`expectedRevision`. When it is, the daemon instead compares the file's length,
modified time, change time and `nativeId` with those recorded for that revision
before and after staging the range, and conflicts on any difference. So reading
a large file as ranges bound to one revision hashes it once, not once per range.
The range is staged before its descriptor is announced; a conflict returns no
stream. The stream digest covers the range; the client hashes the assembled
ranges, compares the result with the version's `sha256`, and discards them on a
mismatch or on any conflict. A watch event or remembered mtime alone never
stands in for these checks.

`consistency: checked` cannot exclude undetected in-place racing writes, including
mixed reads; the digest still describes precisely the observed bytes. In 0.4
`consistency` is always `checked`, and no snapshot guarantee is inferred;
`snapshot`, which would promise coherent bytes from one filesystem snapshot, is
reserved for `file.snapshot-v1` in a later protocol version. Checked-read
limitations and those of concurrent writers that do not cooperate stay as
stated. No universal atomic filesystem guarantee is implied. Symlink/reparse traversal is checked on opened handles; a location whose
final component is a symlink or reparse point reports the target's bytes and the
link's own `nativeId`, and retargeting shows up as `replaced`.

Saves treat a final link by mode. Replace resolves it on opened handles: when the
resolved target is inside a registered root, the daemon checks, stages and
publishes in the target's directory and leaves the link in place; otherwise the
save fails `unsupported` with disposition `none`. Create never follows a link: a
link at the location, dangling or not, is an existing entry and conflicts.
Daemon writers serialize on the resolved native target, the parent directory's
native identity plus the final name compared under that volume's case rules, so
saves through nested roots, two roots or case aliases of one file take the same
lock.

`file.archive` (added in 0.4) lists an archive's entries on the daemon, so
a client shows what a remote archive holds without downloading it. It
reads `.zip`, `.tar`, `.tar.gz`, `.tgz`, `.tar.xz` and `.tar.zst`, by the
file's name, ignoring case; a file whose name gives none of these is
recognized by its first bytes (a zip header, a gzip, xz or zstd stream,
taken to hold a tar, or a tar header's `ustar` magic). A zip's listing is its
central directory; a tar's is read as a stream, each entry's data skipped
and nothing extracted or written. `ArchiveEntry` is `{segments: [Name],
kind: "file"|"directory"|"symlink"|"other", length: U64, modifiedAt:
Time|null}`: the entry's path inside the archive split at `/`, empty and
`.` parts dropped, each part a `utf8` name, or `unix-bytes` when it is not
UTF-8 on any platform; `length` is the uncompressed size of a file and 0
for anything else; `modifiedAt` is the recorded time, a zip's (which names
no zone) read as UTC. Tar hard links, devices and pipes are `other`; pax
and GNU extension headers are not entries.

`version` is a complete observation of the archive, as `file.stat` gives;
with `expectedRevision` it is checked as `file.read` checks a revision, and
a different file conflicts with the current revision in `details`. Pages
bind the listing to the archive's revision, so a cursor from before the
archive changed returns `historyLost`. A listing holds at most 100,000
entries, and a compressed tar is decompressed to at most 4 GiB; past either
it stops, and every page says `truncated: true`.
`total` counts the entries listed. A file of no known format is
`unsupported`; one whose format is known but whose bytes do not read is
`io` with `details.reason` `"corrupt"`; a compressed stream needing a window
over 128 MiB is `unsupported`. An archive larger than
`fileObservationBytes` returns `limit`, as `file.stat` does.

```json
{"jsonrpc":"2.0","id":"z1","method":"file.archive","params":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"site.tar.gz"}]},"limit":2}}
{"jsonrpc":"2.0","id":"z1","result":{"version":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"site.tar.gz"}]},"revision":"rev7","length":"18734","sha256":"5f1d3a0c9b7e2a4f6c8d0e1b3a5c7e9f1a2b4c6d8e0f1a3b5c7d9e1f2a4b6c8d","modifiedAt":"2026-12-19T10:30:02.000Z","mediaType":"application/octet-stream","kind":"binary","encodingHint":"unknown","lineEndings":null,"nativeId":"fd00:21:9f3a90","consistency":"checked"},"items":[{"segments":[{"encoding":"utf8","value":"site"}],"kind":"directory","length":"0","modifiedAt":"2026-12-19T10:30:02.000Z"},{"segments":[{"encoding":"utf8","value":"site"},{"encoding":"utf8","value":"index.html"}],"kind":"file","length":"5120","modifiedAt":"2026-12-19T10:30:02.000Z"}],"nextCursor":"c5b2e7a1d9c3f4086-2","snapshotId":"c5b2e7a1d9c3f4086","total":3,"truncated":false}}
{"jsonrpc":"2.0","id":"z2","method":"file.archive","params":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"site.tar.gz"}]},"expectedRevision":"rev7","cursor":"c5b2e7a1d9c3f4086-2"}}
{"jsonrpc":"2.0","id":"z2","result":{"version":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"site.tar.gz"}]},"revision":"rev7","length":"18734","sha256":"5f1d3a0c9b7e2a4f6c8d0e1b3a5c7e9f1a2b4c6d8e0f1a3b5c7d9e1f2a4b6c8d","modifiedAt":"2026-12-19T10:30:02.000Z","mediaType":"application/octet-stream","kind":"binary","encodingHint":"unknown","lineEndings":null,"nativeId":"fd00:21:9f3a90","consistency":"checked"},"items":[{"segments":[{"encoding":"utf8","value":"site"},{"encoding":"utf8","value":"logo.png"}],"kind":"file","length":"13312","modifiedAt":"2026-12-19T10:30:02.000Z"}],"nextCursor":null,"snapshotId":"c5b2e7a1d9c3f4086","total":3,"truncated":false}}
{"jsonrpc":"2.0","id":"z3","method":"file.archive","params":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]}}}
{"jsonrpc":"2.0","id":"z3","error":{"code":-32012,"message":"Not an archive of a known format","data":{"kind":"unsupported","retry":"never"}}}
```

`file.preview` (added in 0.4) makes a preview on the daemon with the tools on
its host, so a client shows a remote PDF or video without downloading it. A
file is a PDF when its name ends in `.pdf`, ignoring case, or its first bytes
are `%PDF-`; any other file is asked of `ffprobe`. `PreviewDetails` is
`{pages?: Count, durationMs?: U64, width?: Count, height?: Count, codec?:
string, tags?: {string: string}}`, each field present where it applies and is
known:

| File | `image` | `details` | Made with |
| --- | --- | --- | --- |
| PDF | The first page, scaled in proportion so its longer side fits the box | `pages`, from `pdfinfo` where it is installed, else from the document's page tree; absent when neither gives it | `pdftoppm -f 1 -l 1 -png`; `pdfinfo` |
| Video | A frame from a tenth of its duration (the first when that fails), scaled down in proportion to fit and never up | `durationMs`, `width`, `height` (its resolution), `codec`, `tags` | `ffprobe -show_format -show_streams`; `ffmpeg` |
| Audio | None | `durationMs`, `codec`, `tags` | `ffprobe` |

A file with a video stream that is not cover art is a video; else one with
an audio stream is audio. `codec` is the stream's codec name; `tags` are the
container's tags, then the stream's, at most 32, each name at most 64 bytes
and each value cut to 256. The daemon finds each tool by name on the login
`PATH`, then on its own, and runs it with no input; a tool that is missing
returns `unsupported` with `details.tool` naming it, to be installed on the
workspace's host. The daemon never installs anything. A tool still
running after 60 seconds is stopped (`deadline`, `details.tool`), as is one
still running when the request's deadline passes; a tool that fails returns `io` with `details.reason` `"tool"`, the `tool`, its
`exitCode` and its `native` error text. A file `ffprobe` finds no video or
audio in is `unsupported` without a `tool`. An image larger than
`fileChunkBytes` returns `limit`.

`version` and `expectedRevision` are as `file.archive` gives and checks
them; a file that changes while its preview is made returns `unstable`.
`image` is a finite download stream as `file.read` announces one, its
`length` and `sha256` describing the whole PNG.

The daemon caches what it makes under its state directory, in
`previews/<workspaceId>/`, keyed by the file's SHA-256 and the requested
size: the same content at the same size is served from the cache, at any
revision, path or incarnation, without running a tool. A workspace's cache
holds at most 256 MiB; storing past that evicts the least recently used
previews first.

```json
{"jsonrpc":"2.0","id":"v1","method":"file.preview","params":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"report.pdf"}]},"width":640,"height":480,"credit":"1048576"}}
{"jsonrpc":"2.0","id":"v1","result":{"version":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"report.pdf"}]},"revision":"rev8","length":"48213","sha256":"0c4e1a7b9d2f3e5a6b8c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d9e0f1a","modifiedAt":"2026-12-19T10:30:02.000Z","mediaType":"application/pdf","kind":"binary","encodingHint":"unknown","lineEndings":null,"nativeId":"fd00:21:9f3a91","consistency":"checked"},"details":{"pages":12},"image":{"stream":9,"direction":"download","kind":"file","length":"38410","sha256":"7d1e0f2a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6","owner":"pv4f1c"}}}
{"jsonrpc":"2.0","id":"v2","method":"file.preview","params":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"tone.flac"}]},"width":640,"height":480}}
{"jsonrpc":"2.0","id":"v2","result":{"version":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"tone.flac"}]},"revision":"rev9","length":"26418","sha256":"9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b","modifiedAt":"2026-12-19T10:30:02.000Z","mediaType":"application/octet-stream","kind":"binary","encodingHint":"unknown","lineEndings":null,"nativeId":"fd00:21:9f3a92","consistency":"checked"},"details":{"durationMs":"1500","codec":"flac","tags":{"artist":"Scryne","title":"A tone"}}}}
{"jsonrpc":"2.0","id":"v3","method":"file.preview","params":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"clip.mp4"}]},"width":640,"height":480}}
{"jsonrpc":"2.0","id":"v3","error":{"code":-32012,"message":"ffprobe is not installed on the workspace's host","data":{"kind":"unsupported","retry":"never","details":{"tool":"ffprobe"}}}}
```

### Opening on the host

| Method | Parameters | Result and semantics |
| --- | --- | --- |
| `host.open` | Mutation fields; `location: Location, mode: "default"\|"show", allowExecutable: boolean` | `{}` once the host's opener accepted the request; `default` opens the file or folder with the host's default application; `show` opens the host's file manager with the item selected; deduplicates by operation ID |

A client opens a workspace's files on that workspace's host, its own machine
included, only through `host.open`. The location resolves inside a registered
root as other file requests do: another workspace's location or an unknown root
is `notFound`, and an item whose resolved path lies outside every root, through
a link, is `unsupported`. A repeated operation ID returns the stored outcome
and opens nothing again.

The daemon runs `open`/`open -R` on macOS, `ShellExecute` or
`explorer /select,` on Windows, and `xdg-open` or the freedesktop
`FileManager1.ShowItems` call elsewhere (the item's folder opens with
`xdg-open` when no file manager answers), with its captured login environment
plus the desktop session's display variables. The item's path reaches each
program as one argument, never through a shell. The request is accepted when
the program exits successfully or is still running after five seconds; one that
fails sooner fails `io` with its error output (Explorer's exit status, which says nothing, is not read).

Without a desktop session for the daemon user it returns `unsupported` with
`details.reason: "no-desktop"` and opens nothing. A macOS daemon has one when
its user owns the console (`/dev/console`), a Windows daemon when it runs on a
visible window station (an interactive logon, not a service or an SSH
session), and any other daemon when `WAYLAND_DISPLAY` or `DISPLAY` is set in
its own environment, its captured login environment or the systemd user
manager's (`systemctl --user show-environment`, read again for each request,
so a daemon started before the user logged in finds the later session); the
display variables (`DISPLAY`, `WAYLAND_DISPLAY`, `XAUTHORITY`,
`DBUS_SESSION_BUS_ADDRESS`, `XDG_RUNTIME_DIR`, `XDG_CURRENT_DESKTOP`,
`XDG_SESSION_TYPE`, `XDG_SESSION_DESKTOP`, `DESKTOP_SESSION`) come from the
first of those that names a display.

In `default` mode, when `allowExecutable` is false and the item is of a type the
host executes (a Unix file with an execute bit; a macOS `.app`, `.command`,
`.terminal`, `.tool`, `.workflow`, `.action`, `.pkg`, `.mpkg` or `.jar`; a Linux
`.desktop` entry; a Windows `PATHEXT` extension, `.hta`, `.scr`, `.pif`, `.cpl`,
`.msc`, `.reg`, `.jar`, `.application`, `.appref-ms`, `.settingcontent-ms`,
shortcut (`.lnk`, `.url`) or installer (`.msi`, `.msp`, `.msix`, `.msixbundle`,
`.appx`, `.appxbundle`)), the daemon opens nothing and returns `conflict` with
`details.reason: "executable"`; the client confirms and repeats the request with
`allowExecutable: true`. A link counts by its own name and its target's. `show`
never executes the item.

```json
{"jsonrpc":"2.0","id":"h1","method":"host.open","params":{"operationId":"opH1","deadlineMs":10000,"location":{"workspaceId":"w1","rootId":"r1","segments":[{"encoding":"utf8","value":"README.md"}]},"mode":"show","allowExecutable":false}}
{"jsonrpc":"2.0","id":"h1","result":{"operation":{"operationId":"opH1","method":"host.open","state":"succeeded","disposition":"committed","acceptedAt":"2026-12-11T10:00:00.000Z","retainUntil":"2026-12-12T10:00:00.000Z","value":{}}}}
{"jsonrpc":"2.0","id":"h2","method":"host.open","params":{"operationId":"opH2","deadlineMs":10000,"location":{"workspaceId":"w1","rootId":"r1","segments":[{"encoding":"utf8","value":"build.sh"}]},"mode":"default","allowExecutable":false}}
{"jsonrpc":"2.0","id":"h2","result":{"operation":{"operationId":"opH2","method":"host.open","state":"failed","disposition":"none","acceptedAt":"2026-12-11T10:00:01.000Z","retainUntil":"2026-12-12T10:00:01.000Z","error":{"code":-32005,"message":"build.sh: it is marked executable, so opening it may run it","data":{"kind":"conflict","retry":"resync","operationId":"opH2","details":{"reason":"executable"}}}}}}
{"jsonrpc":"2.0","id":"h3","method":"host.open","params":{"operationId":"opH3","deadlineMs":10000,"location":{"workspaceId":"w1","rootId":"r1","segments":[{"encoding":"utf8","value":"build.sh"}]},"mode":"default","allowExecutable":true}}
{"jsonrpc":"2.0","id":"h3","result":{"operation":{"operationId":"opH3","method":"host.open","state":"succeeded","disposition":"committed","acceptedAt":"2026-12-11T10:00:04.000Z","retainUntil":"2026-12-12T10:00:04.000Z","value":{}}}}
```

### Save state machine

`file.save` has Mutation fields plus:

| Field | Type / meaning |
| --- | --- |
| `target` | Location of the file |
| `mode` | `replace` or `create` |
| `expectedRevision` | Revision for replace, null for create-if-absent |
| `uploadId` | Ready file-purpose upload; exact encoded intended bytes |
| `sha256`, `length` | Digest, U64 matching verified upload |

Success value is `{version: FileVersion, effect: "written"|"unchanged"|"created"}`.
Replace publishes atomically at the location where the platform supports it, so
the resulting `nativeId` normally changes; the location identity does not. A
native metadata/permission preservation failure returns a visible error, never
silently changes mode/owner. Media type, kind and encoding are hints; clients
preserve encoding and line endings unless the user deliberately changes them.
Unsupported encodings stay preview/export resources.

| State / boundary | Required behavior |
| --- | --- |
| Local preparation | Editor: commit operation identity, target, precondition, base, submitted bytes and local generation to client recovery before sending; visible failure prevents claiming recoverable save. Light: write the pending-save record of [client profiles](#client-profiles), or tell the user the outcome will not survive a restart |
| Uploading | Verify complete length/digest before admission; interrupted uploads have no filesystem effects |
| Admitting | Reserve bounded preimage/submitted/staging/journal capacity; serialize daemon writers on the resolved native target; persist operation |
| Checking | Fresh revision/byte observation at the location; mismatch fails with conflict and disposition none; detected instability fails unstable |
| Staging | Retain checked preimage and submitted bytes; preserve supported metadata; recheck target immediately before publication |
| Publishing replace | Atomic replacement of the resolved target where supported, through a final link only when its target is inside a registered root; fail unsupported if safe publication is unavailable; final check/replace race with external writers remains possible |
| Publishing create | Atomic no-replace publication that never follows a link; any existing entry, including a dangling link, conflicts and is never overwritten; unsupported filesystem fails unsupported |
| Verifying | Reopen the location, verify resulting bytes; detected external interference records unknown or partial evidence, never a false uncomplicated success |
| Completing | Persist result before reporting succeeded/committed; unchanged is allowed only after exact byte comparison and normal revision checks |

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
record requires comparing actual revision/content and retained recovery. A new
explicit Save after reconciliation uses a new operation ID and fresh
precondition. Never infer old success from equal bytes or retry an unknown write
with a new ID automatically.

### Client editing and deletion recovery

The daemon has no `editMode`, merge, autosave or draft command. Everything the
editor profile does between a read and an explicit `file.save`, including the
two-second recovery checkpoint, hash-first reconnect, merge preview, deletion
restoration and Save/Discard/Cancel, is the shared client core's state machine in
[client editing](client-editing.md). The daemon's obligations toward it are
exactly the ones above: conditional reads and saves, `hashMatches` on stat,
watch hints, atomic create-if-absent for restoration, and retained operation
outcomes and recovery blobs.

## Confined read scopes

The daemon does not render, fetch links or keep navigation state; those are
client concerns. What it provides for previews is a file server with a document
root: a scope is the set of roots that content-originated reads may touch, and
`file.read` with a `scopeId` refuses anything outside it, including symlink and
reparse escapes that a client checking path strings could not detect. The
trusted client broker opens a scope; renderers never hold credentials or issue
daemon RPC. Scope constrains content-originated fetches, not the authority of
the authenticated developer. Scope IDs are connection-local, expire after ten
minutes without broker use, and are reacquired after reconnect.

| Method | Params | Result |
| --- | --- | --- |
| `scope.open` | `source: FileRef`, exactly one of `projectId: Id` or `directory: Location` | `{scopeId: Id, roots: [Location], expiresInMs: 600000}`; project roots or explicitly opened standalone directory |
| `scope.resolve` | `scopeId, source: FileRef, reference: string` (≤ 8192 bytes), `purpose: "document"\|"asset"` | `{kind: "workspace", file: FileRef, fragment: string\|null}` or `{kind: "external", url: string}` or `{kind: "fragment", fragment: string}` |
| `scope.close` | `scopeId` | `{closed: boolean}`; invalidate renderer broker handles |

Reference parsing follows [URI reference syntax](https://www.rfc-editor.org/rfc/rfc3986.html).
`scope.open` verifies that source is inside the selected scope, and resolve
rechecks source location and scope before interpreting a reference. Resolve
relative to source's daemon location, never cache file, current UI cwd or client
localhost. Decode percent escapes once before path validation; reject encoded
separators, NUL, malformed encodings and invalid native components. Normalize
dot segments then verify every opened target stays under an allowed root,
including symlink/reparse traversal and replacement races. Root-absolute paths
are resolved on the daemon only if within scope. Cross-workspace targets,
escaping traversal and outside absolute paths return permissionDenied, requiring
explicit user navigation and a new scope. Query strings on workspace file
references are unsupported; fragment is separate and does not affect file bytes.
An empty reference identifies source; a fragment-only reference needs no fetch.
HTTP(S) references return external without fetching; other schemes are unsupported.
External assets are blocked even if reference parsing succeeded.

`file.read` with scopeId revalidates scope at the opened-handle boundary on every
range; resolution does not grant everlasting access. On rename re-resolve relative
resources from the new location. Resource broker handles are opaque,
preview-bound and expire on close; they contain no raw privileged filesystem URL.
No separate HTTP file server is required. `scope.resolve` exists because the
daemon knows case sensitivity, symlinks and existence on its filesystem, so one
round trip answers what a client would otherwise guess; it never fetches. HTTP(S)
links, fragments, scroll positions, navigation history, disposable caches,
sanitization, HTML isolation and Mermaid limits are client policy in
[client editing](client-editing.md#preview-caches-and-live-refresh), never daemon
session state.

## Availability and resource limits

`daemon.inspect {}` returns `{state: "running"|"draining", revision: Revision,
sessions: Count, operations: Count}`. To stop, paginate synchronized session rows
and call `daemon.stop` with Mutation fields, `expectedRevision: Revision` from
inspect and `sessionIds: [Id]` explicitly confirmed by the user. Any new session
or accepted operation changes inspect revision and refuses stale confirmation.
Compare this revision before admitting the stop/retire operation itself; its own
admission does not invalidate its precondition. Draining also rejects new
project/session metadata mutations; status updates and attention actions continue.
Success means the confirmed scope is terminated and state flushed; final outcome
is persisted before close, and can be queried on next start. Unknown remains
possible after a crash. `daemon.retire` with Mutation fields and expectedRevision
enters draining (success `{state: "draining"}`); it does not kill processes.
Retired daemon exits only after sessions/accepted operations drain, then closes
viewers. Empty ordinary daemon never exits merely because it is idle.

Only one daemon holds the workspace writer lock. Replacement waits for retirement
or explicit stop; incompatible clients report both protocol versions. Because the
retired process drains until its sessions end, upgrading the daemon ends every
live agent session; the replacement reattaches nothing. Descriptor handoff
(`SCM_RIGHTS` on Unix) is a possible future extension and is not available on
Windows. No connection helper or UI silently upgrades it. UI/network/helper
failure leaves sessions running. Daemon failure marks unproved processes lost,
never claims reattachment. Workspace identity and durable metadata survive
restart; incarnation handles do not. Restarting a tool or resuming its
conversation is explicit new launch.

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
wire byte values are JSON Counts unless U64 explicitly noted. Every byte limit
on a message counts decompressed bytes.

| Key | Default | Overflow / accounting |
| --- | --- | --- |
| `textMessageBytes` | 1048576 | Reassembled text/batch; close 1009 before dispatch |
| `binaryPayloadBytes` | 65536 | Excludes 16-byte header; close 1009 |
| `jsonDepth`, `batchItems` | 32, 16 | Reject before expensive decoding/dispatch |
| `connections`, `unauthenticatedConnections` | 32, 8 | Per daemon; refuse upgrade; not reserved for an IP. Each listener also has at most `connections` sockets in TLS or the upgrade; more wait to be accepted |
| `authAttemptsPerMinute` | 60 | Per daemon and peer, burst 10; HTTP 429 with `Retry-After` seconds, then backoff; no secret-bearing diagnostics |
| `requestsPerConnection`, `requestsGlobal` | 32, 256 | In-flight request members; limit before dispatch |
| `requestsPerSecond` | 100 | Per connection token bucket, burst 200; `connection.ping`, `stream.credit`, `stream.finish` and `terminal.focus` are exempt and counted by `controlPerSecond` instead; repeated abuse closes 1008 |
| `controlPerSecond` | 400 | Per connection token bucket, burst 800, over `connection.ping`, `stream.credit`, `stream.finish`, `terminal.focus` and invalid notifications, including credit that grants nothing new; exhaustion closes 1008 |
| `requestIdHistory` | 1024 | Completed request IDs remembered per connection for duplicate detection, in addition to in-flight ones |
| `deadlineMaxMs`, `jobDeadlineMaxMs` | 120000, 3600000 | Ordinary mutation / job deadline ceiling; larger values are rejected `-32602` |
| `subscriptionsPerConnection`, `subscriptionsGlobal` | 32, 512 | Includes file watches and state subscriptions |
| `scopesPerConnection`, `scopesGlobal` | 32, 512 | Confined read scope admission; expire idle scopes and refuse excess |
| `eventHistoryBytes`, `eventHistoryMs` | 8388608, 60000 | Per daemon, earliest threshold drops history; slow subscriptions resync |
| `snapshotBytes`, `snapshotMs` | 16777216, 60000 | Per snapshot immutable rows; limit or expired cursor, no partial publication |
| `pageBytes`, `pageItems` | 262144, 200 | Per page; oversized single row fails limit, never silently disappears |
| `streamsPerConnection`, `streamsGlobal` | 128, 1024 | Includes both directions, terminal, input, checkpoint and job streams. A live terminal holds two, three while it attaches, so the default serves about 40 live terminals per client with transfers; memory stays bounded by `connectionQueueBytes` and `daemonMemoryBytes` |
| `streamWindowBytes` | 1048576 | Per bulk stream outstanding credit; bounded staging/socket accounting |
| `connectionQueueBytes`, `controlReserveBytes` | 8388608, 262144 | Reserve is inside queue; bulk cannot consume it; stalled control closes after 10 s |
| `daemonMemoryBytes` | 536870912 | All protocol queues, parsed state, terminal models, snapshots, worker buffers; refuse admission, shed slow viewers, never unbounded allocation |
| `sessions` | 512 | Live processes; refusal leaves current sessions running; sized for the reference workflow of many repositories, agents, tunnels and monitors |
| `terminalStateBytes`, `checkpointBytes` | 16777216, 16777216 | Per canonical session / encoded complete checkpoint; a run-encoded 250×60 checkpoint with 200 scrollback rows is under 1 MiB even fully colored; trim oldest history, report limits, reject unsupported size/attach |
| `terminalScrollbackRows`, `checkpointScrollbackRows` | 10000, 200 | Retained per session / included in a checkpoint; older rows page through `terminal.scrollback` |
| `terminalUpdateBytes` | 1048576 | One `Update` record; a larger redraw becomes a replacement checkpoint |
| `checkpointsPerSession`, `checkpointBytesGlobal` | 2, 134217728 | In-progress immutable copies; share identical snapshots; cancellation releases partial copies |
| `terminalHistoryBytes`, `terminalHistoryMs` | 8388608, 30000 | Per live session delta ring; missing output requires checkpoint |
| `terminalInputBytes`, `terminalInputQueueBytes` | 4096, 65536 | Per input frame / per attachment input-stream window (admitted but not yet written); larger frames are refused `limit` |
| `inputCreditCoalesceMs` | 20 | Longest the daemon holds a delivered range or input credit before sending `event.inputDelivered` or `event.streamCredit`; merged events mean the same as one per frame |
| `clientHeldInputBytes` | 4096 | Shared client core definitely-unsent buffer; visible overflow, never replay uncertain bytes |
| `fileChunkBytes`, `saveBytes` | 4194304, 16777216 | Range / submitted save bound; explicit error, not truncation |
| `fileObservationBytes` | 1073741824 | Maximum file size for baseline hash observation; larger file returns limit; explicit finite configuration may increase |
| `uploadsPerConnection`, `stagingBytes` | 8, 268435456 | Ready and receiving file uploads; staging is daemon disk; expiry/cancel frees it |
| `activeOperations`, `operationRecords` | 128, 100000 | Durable admission reservation; no unexpired record eviction; input frames and focus reports create none |
| `operationRecoveryBytes` | 1073741824 | Daemon disk preimage/submitted/temp/journal accounting; refuse saves before effects when full |
| `operationRetentionMs` | 86400000 | Minimum outcome/recovery retention absent explicit blob ack; dedup record retained regardless of ack |
| `exitHistoryBytes`, `exitHistoryMs` | 1073741824, 86400000 | Disk; oldest exited terminal content evicted first with marker |
| `gitConcurrency`, `gitStatusEntries`, `gitSlowMs` | 8, 10000, 2000 | Concurrent Git subprocesses / entries per status before `truncated` / threshold for `slow` |
| `discoveryDepth`, `discoveryDirectories`, `discoveryMs` | 6, 20000, 2000 | Repository walk bounds per root; `stoppedIn` reports where the budget ended |
| `searchResults`, `searchNamesIndexEntries` | 10000, 1000000 | `search.text` hits before `partial` / name index size before roots are reported unindexed |
| `credentials`, `sharedRows` | 4096, 100000 | Includes revoked-token tombstones / durable metadata and attention; reject new records until explicit safe cleanup |

Adapters additionally enforce finite process/thread/fd/disk budgets; OS exhaustion
returns a portable limit/io result. No worker/thread-per-request growth outside
the global request/memory budgets. Terminal history and checkpoint allocations
also count toward daemonMemoryBytes: per-resource limits are ceilings, not
reservations allowing their sum to exceed the global limit. Slow input consumers
cannot fill unbounded PTY queues; the input-stream window bounds admitted input.

An archive listing (`file.archive`, 0.4) holds at most 100,000 entries, a
fixed bound that is not a `limits` key: past it the listing stops and every
page says `truncated: true`. Decompressing an archive's stream to list it
needs at most a 128 MiB window; a stream that needs more is `unsupported`.
It reads at most 4 GiB of decompressed bytes, also a fixed bound; past them
the listing is `truncated` the same way.
The daemon keeps the last four listings by revision, so paging one reads
the archive once.

A preview (`file.preview`, 0.4) is made at most 4096 pixels each way, by at
most two previews at once on a daemon; each tool runs at most 60 seconds
and its image is at most `fileChunkBytes`. The preview cache holds at most
256 MiB per workspace on the daemon's disk, least recently used evicted
first. These are fixed bounds, not `limits` keys.

## Concrete exchanges and interruption walkthroughs

Each JSON line is one text message, except an array which is one batch. Direction
is stated in prose. Binary descriptions use the header layout above. Omitted
exchanges are explicitly described; examples do not introduce optional fields.

### Cold start in one page

1. `scryned token new --label laptop` prints a credential ID and secret;
   `scry login` stores the secret under a connection profile.
2. Client reads the protected descriptor, opens WSS to its `url`, verifies the
   `spkiSha256` pin and requests subprotocol `scryne.rpc`.
3. `connection.initialize` with the token; the result carries incarnation,
   `connectionId` and `limits`. Start pinging every ten seconds.
4. `state.subscribe` for `project`, `root`, `session`, `attention` (a desktop
   adds `profile` and `repository`); page the snapshot; `state.ready`.
5. `terminal.create` by `profileId`, or `terminal.attach` an existing session.
   The attach result names the checkpoint, output and input streams.
6. `stream.credit` on the checkpoint stream (or pass `credit` on attach), verify
   the bytes, `stream.finish`, publish the screen, `terminal.ready`, then credit
   the output stream.
7. The user types: one binary frame per key on the input stream. The first
   frame acquires the free terminal; `event.inputDelivered` confirms delivery
   and `event.streamCredit` returns the window.
8. Page older scrollback with `terminal.scrollback` on demand.

### Initialize, unsupported and malformed requests

Client over verified WSS sends (example secret is a placeholder, not usable):

```json
{"jsonrpc":"2.0","id":"r1","method":"connection.initialize","params":{"version":{"major":0,"minor":4},"workspaceId":"w1","client":{"installationId":"installA","instanceId":"runA","name":"scry","version":"0.3","kind":"cli","profile":"light"},"auth":{"kind":"token","secret":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}}}
```

Daemon returns the initialize schema and all effective limit keys; client checks
workspace/incarnation and syncs core rows. An authenticated client of protocol
0.3 receives this response then close 1008; an authenticated ready connection
can also receive these errors:

```json
{"jsonrpc":"2.0","id":"r1","error":{"code":-32002,"message":"This daemon speaks protocol 0.4; the client speaks 0.3","data":{"kind":"incompatible","retry":"never","details":{"clientVersion":{"major":0,"minor":3},"serverVersion":{"major":0,"minor":4}}}}}
{"jsonrpc":"2.0","id":"r2","method":"terminal.frobnicate","params":{}}
{"jsonrpc":"2.0","id":"r2","error":{"code":-32601,"message":"Method not found"}}
{"jsonrpc":"2.0","id":"r3","method":"file.read","params":{"expectedRevision":7}}
{"jsonrpc":"2.0","id":"r3","error":{"code":-32602,"message":"File location, revision string and range required"}}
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
publication. On a workspace with synchronized project `p1`, root `root1` and
profile `shell`:

```json
{"jsonrpc":"2.0","id":"r8","method":"terminal.create","params":{"operationId":"opCreate","deadlineMs":10000,"projectId":"p1","profileId":"shell","cwd":{"workspaceId":"w1","rootId":"root1","segments":[]},"size":{"cols":80,"rows":24},"meta":{}}}
```

If the reply is lost, reconnect and lookup, not a second launch:

```json
{"jsonrpc":"2.0","id":"q1","method":"operation.get","params":{"operationId":"opCreate"}}
{"jsonrpc":"2.0","id":"q1","result":{"operation":{"operationId":"opCreate","method":"terminal.create","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:00:00.000Z","retainUntil":"2026-11-23T10:00:00.100Z","value":{"sessionId":"s1"}}}}
```

Client attaches s1 after sync. If lookup returns null after retention, the
client does not resend `opCreate`; it reconciles session rows and explicitly
chooses whether to launch new work. Daemon restart with uncertain spawn records
unknown, not successful reattachment.

### Terminal input, takeover and interrupted reconstruction

For a compact reconstruction fixture, sSmall is an existing 1×1 terminal with
an all-black palette and empty screen. These are complete messages:

```json
{"jsonrpc":"2.0","id":"t0","method":"terminal.attach","params":{"sessionId":"sSmall","credit":"4096"}}
{"jsonrpc":"2.0","id":"t0","result":{"attachmentId":"a1","checkpointId":"cp1","sequence":"40","mode":"checkpoint","historyGap":false,"control":{"generation":"8","holder":null,"leaseRemainingMs":0},"checkpoint":{"stream":7,"direction":"download","kind":"checkpoint","length":"3037","sha256":"833330f23f6382014317e1d46cc7975eaa57dccbfe949449eacb71c0bbb9c4c0","owner":"a1"},"output":{"stream":8,"direction":"download","kind":"terminal","length":null,"sha256":null,"owner":"a1"},"input":{"stream":9,"direction":"upload","kind":"input","length":null,"sha256":null,"owner":"a1"},"features":["cells","scrollback","alternate-screen","cursor","palette","title","links","input-modes","color-queries","focus-events"],"limitations":["images","extended-keyboard","clipboard"]}}
```

No event grants the input stream's first credit: it starts at
`terminalInputQueueBytes`, 65536 here. The checkpoint's binary payload is exactly the following one-line UTF-8 JSON,
without a trailing newline. Its length and SHA-256 match the descriptor above.
It is Screen data, not a JSON-RPC message:

```json
{"format":"screen-v1","size":{"cols":1,"rows":1},"primary":[{"runs":[{"n":1}]}],"alternate":[{"runs":[{"n":1}]}],"scrollback":{"base":"0","total":0,"rows":[]},"active":"primary","cursor":{"row":0,"col":0,"visible":true,"shape":"block","blink":false},"title":"","modes":{"applicationCursor":false,"applicationKeypad":false,"bracketedPaste":false,"focusEvents":false,"mouse":"off","mouseEncoding":"legacy"},"palette":["#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000"],"defaultForeground":"#ffffff","defaultBackground":"#000000"}
```

Daemon sends those bytes on stream 7 at offset zero with final flag 1, within
the 4096-byte initial credit. Client verifies them, sends stream.finish with the
descriptor digest and receives `{"complete":true}` as its result. Stream 8 needs
separate credit before updates. An example output record body at sequence 41 is
`{"sequence":"41","changes":[{"type":"state","title":"shell"}]}`; the binary
stream prefixes that body's UTF-8 byte length as four big-endian bytes.

After verifying the checkpoint, client sends terminal.ready, then types a
newline. The input frame is one binary message, hex
`01 00 00 00 00 00 00 09 00 00 00 00 00 00 00 00 0a`: version 1, data flags,
stream 9, offset 0, payload `0a`. The free terminal is acquired by that frame;
the daemon publishes the control change through the session row, reports the
byte delivered and returns its credit:

```json
{"jsonrpc":"2.0","id":"t1","method":"terminal.ready","params":{"attachmentId":"a1","checkpointId":"cp1","sequence":"40"}}
{"jsonrpc":"2.0","id":"t1","result":{"ready":true}}
{"jsonrpc":"2.0","method":"event.state","params":{"subscriptionId":"sub1","sequence":"42","changes":[{"action":"put","kind":"session","id":"sSmall","row":{"kind":"session","id":"sSmall","revision":"rv9","value":{"projectId":"p1","profileId":"shell","argv":["/bin/sh","-l"],"cwd":{"workspaceId":"w1","rootId":"root1","segments":[]},"liveCwd":null,"label":null,"title":"shell","agentConversationId":null,"meta":{},"state":"running","size":{"cols":1,"rows":1},"control":{"generation":"9","holder":"connA","leaseRemainingMs":5000},"exit":null,"history":"available","startedAt":"2026-11-22T09:59:00.000Z"}}}]}}
{"jsonrpc":"2.0","method":"event.inputDelivered","params":{"attachmentId":"a1","offset":"0","length":1}}
{"jsonrpc":"2.0","method":"event.streamCredit","params":{"stream":9,"through":"65537"}}
```

B's frame while A holds generation 9 is refused without touching the PTY. B's
input stream is 12; its credit still returns, so refusals never close B's
window:

```json
{"jsonrpc":"2.0","method":"event.inputRefused","params":{"attachmentId":"bAttach","offset":"0","length":1,"reason":"held","control":{"generation":"9","holder":"connA","leaseRemainingMs":3100}}}
{"jsonrpc":"2.0","method":"event.streamCredit","params":{"stream":12,"through":"65537"}}
```

Explicit takeover from a fully ready B attachment replaces A; A's resize is then
refused with the control as it stands, and the size is unchanged:

```json
{"jsonrpc":"2.0","id":"b1","method":"terminal.takeControl","params":{"operationId":"opTake","deadlineMs":1000,"attachmentId":"bAttach","expectedGeneration":"9"}}
{"jsonrpc":"2.0","id":"b1","result":{"operation":{"operationId":"opTake","method":"terminal.takeControl","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:01:01.000Z","retainUntil":"2026-11-23T10:01:01.000Z","value":{"control":{"generation":"10","holder":"connB","leaseRemainingMs":5000}}}}}
{"jsonrpc":"2.0","id":"t4","method":"terminal.resize","params":{"operationId":"opSize","deadlineMs":1000,"attachmentId":"a1","expectedGeneration":"9","size":{"cols":100,"rows":30}}}
{"jsonrpc":"2.0","id":"t4","result":{"operation":{"operationId":"opSize","method":"terminal.resize","state":"failed","disposition":"none","acceptedAt":"2026-11-22T10:01:02.000Z","retainUntil":"2026-11-23T10:01:02.000Z","error":{"code":-32005,"message":"Control changed","data":{"kind":"conflict","retry":"resync","operationId":"opSize","details":{"control":{"generation":"10","holder":"connB","leaseRemainingMs":4000}}}}}}}
```

At B's exact lease deadline, expiry increments generation to 11 before any
frame is checked. B's next frame, at offset 1 after its refused byte, finds the
terminal free and acquires 12; A's would do the same. B then sees
`event.inputDelivered {offset: "1", length: 1}`: its delivered bytes need not
form a prefix of its stream. If A's connection drops with bytes sent but neither
delivered nor refused, those bytes are uncertain: A shows that and never
resends them. PTY delivery does not prove that a command executed.

Five seconds after B's last frame its lease lapses and the generation becomes
13. The user then fits A's view: A sends `null`, which acquires the free
terminal as generation 14. Every attachment's
checkpoint is replaced (`event.terminalReset` with `resize`):

```json
{"jsonrpc":"2.0","id":"t5","method":"terminal.resize","params":{"operationId":"opFit","deadlineMs":1000,"attachmentId":"a1","expectedGeneration":null,"size":{"cols":100,"rows":30}}}
{"jsonrpc":"2.0","id":"t5","result":{"operation":{"operationId":"opFit","method":"terminal.resize","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:01:20.000Z","retainUntil":"2026-11-23T10:01:20.000Z","value":{"size":{"cols":100,"rows":30},"control":{"generation":"14","holder":"connA","leaseRemainingMs":5000}}}}}
```

A reconnect sends resume cp1/40 only if it has that complete state. When history
is gone, attach offers cp2 and historyGap true. Loss halfway through cp2 discards
its partial staging, keeps cp1 stale and disables input. A second reconnect
again requests a complete checkpoint; it cannot claim cp2/its sequence. Full
stream verification and terminal.ready precede replacing display or sending
new input. No reconnect restores connA's old control.

### Equal hashes, offline edits and conditional reads

Example file bytes are exactly UTF-8 `abc`, length 3:
SHA-256 `ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad`.
The location is under registered root1.

```json
{"jsonrpc":"2.0","id":"f1","method":"file.stat","params":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]},"knownSha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}}
{"jsonrpc":"2.0","id":"f1","result":{"version":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]},"revision":"rev2","length":"3","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","modifiedAt":null,"mediaType":"text/markdown","kind":"text","encodingHint":"utf8","lineEndings":null,"nativeId":"fd00:21:9f3a1c","consistency":"checked"},"hashMatches":true}}
```

A retained complete base avoids download/diff and binds to rev2. Local edits
remain edited. If bytes were evicted, read despite hashMatches. If B saved new
bytes while A was offline, stat gives hashMatches false; A reads rev2 for a
merge candidate. A direct writer changing it before the read yields:

```json
{"jsonrpc":"2.0","id":"f2","method":"file.read","params":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]},"expectedRevision":"rev2","offset":"0","length":3}}
{"jsonrpc":"2.0","id":"f2","error":{"code":-32005,"message":"File changed","data":{"kind":"conflict","retry":"resync","details":{"revision":"rev3"}}}}
```

If the writer changes bytes during observation instead, detected instability
returns -32010 after at most two attempts, without publishing mixed-version
ranges as validated. An undetected in-place race remains within checked-read
limitations. A fresh stat/read at rev3 supplies remote bytes; A explicitly applies
an undoable merge, then explicitly saves against a freshly checked revision.
No merge or upload is triggered just by reconnecting.

An agent rewriting the open file by rename-into-place produces a watch event
with kind `replaced` and a new `nativeId`. A Following file document reloads; an Editing draft document
gets the merge preview. Neither asks the user to reconcile identity.

### Save, conflict, unknown result and deletion

Assume uFile is a fully verified upload of `abc`, prepared after explicit Save:

```json
{"jsonrpc":"2.0","id":"f3","method":"file.save","params":{"operationId":"opSave","deadlineMs":10000,"target":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]},"mode":"replace","expectedRevision":"rev3","uploadId":"uFile","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","length":"3"}}
{"jsonrpc":"2.0","id":"f3","result":{"operation":{"operationId":"opSave","method":"file.save","state":"accepted","disposition":"none","acceptedAt":"2026-11-22T10:02:00.000Z","retainUntil":null}}}
```

A competing writer detected before publication produces this final notification:

```json
{"jsonrpc":"2.0","method":"event.operation","params":{"operation":{"operationId":"opSave","method":"file.save","state":"failed","disposition":"none","acceptedAt":"2026-11-22T10:02:00.000Z","retainUntil":"2026-11-23T10:02:00.010Z","error":{"code":-32005,"message":"Target changed before publication","data":{"kind":"conflict","retry":"resync","operationId":"opSave","details":{"revision":"rev4"}}}}}}
```

For a separately reconciled explicit save opSave2, successful completion is:

```json
{"jsonrpc":"2.0","method":"event.operation","params":{"operation":{"operationId":"opSave2","method":"file.save","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:03:00.000Z","retainUntil":"2026-11-23T10:03:00.010Z","value":{"version":{"file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]},"revision":"rev5","length":"3","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","modifiedAt":null,"mediaType":"text/markdown","kind":"text","encodingHint":"utf8","lineEndings":null,"nativeId":"fd00:21:9f3a44","consistency":"checked"},"effect":"written"}}}}
```

Only the submitted generation is saved. If typing advanced, keep Editing draft and
use submitted bytes as base. Otherwise enter Following file, commit recovery transition,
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
never resend `opSave2`. Direct-writer interference detected after publication
records unknown/partial with evidence rather than succeeded. Inspect retained
preimage/submitted recovery when available; no claim recovers an unobserved
external version lost in the final replacement race.

Deletion marks a Following file or Editing draft document deleted without clearing content. Complete
bytes become protected deletion recovery. Explicit Save and restore sends:

```json
{"jsonrpc":"2.0","id":"f4","method":"file.save","params":{"operationId":"opRestore","deadlineMs":10000,"target":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"notes.md"}]},"mode":"create","expectedRevision":null,"uploadId":"uRestore","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","length":"3"}}
```

Atomic no-replace fails conflict if an agent recreates notes.md first, even with
identical bytes. Keep restoration content. Success returns created with a fresh
revision and `nativeId`; only confirmed current-generation restoration returns to
Following file. Unavailable bytes disable restore; Close explicitly releases deletion
recovery, whereas UI shutdown preserves it.

A replace of `.bashrc`, a link to a file outside every registered root, changes
nothing:

```json
{"jsonrpc":"2.0","method":"event.operation","params":{"operation":{"operationId":"opRc","method":"file.save","state":"failed","disposition":"none","acceptedAt":"2026-11-22T10:05:00.000Z","retainUntil":"2026-11-23T10:05:00.010Z","error":{"code":-32012,"message":"Link target is outside every registered root","data":{"kind":"unsupported","retry":"never","operationId":"opRc"}}}}}
```

### Project creation and attention

New project from a picked folder: `root.add` with the native path, then
`project.put` referencing the root, then `terminal.create` in it. Dismissing a
finished agent from the Inbox uses the observed revision:

```json
{"jsonrpc":"2.0","id":"w1","method":"root.add","params":{"operationId":"opRoot","deadlineMs":10000,"nativePath":"/home/dev/src/service"}}
{"jsonrpc":"2.0","id":"w1","result":{"operation":{"operationId":"opRoot","method":"root.add","state":"succeeded","disposition":"committed","acceptedAt":"2026-11-22T10:04:00.000Z","retainUntil":"2026-11-23T10:04:00.000Z","value":{"row":{"kind":"root","id":"root2","revision":"rr1","value":{"displayPath":"/home/dev/src/service","platform":"unix","caseSensitive":true,"exists":true,"repositoryId":null}}}}}}
{"jsonrpc":"2.0","id":"w2","method":"project.put","params":{"operationId":"opProj","deadlineMs":10000,"projectId":"p2","expectedRevision":null,"value":{"name":"service","items":[{"kind":"root","rootId":"root2"}],"meta":{},"createdAt":"2026-11-22T10:04:01.000Z"}}}
{"jsonrpc":"2.0","id":"w3","method":"attention.dismiss","params":{"operationId":"opDismiss","deadlineMs":5000,"sessionId":"s1","expectedRevision":"at7"}}
{"jsonrpc":"2.0","id":"w3","error":{"code":-32005,"message":"Attention changed","data":{"kind":"conflict","retry":"resync","details":{"revision":"at8","status":"needsPermission"}}}}
```

The agent asked for permission between the user's glance and the click; the
newer attention stays unread for every client.

### Linked preview, expiry and refresh/edit race

For source `docs/guide.md` under a project scope, reference `images/a.png` resolves
to `docs/images/a.png`, not an image beside a local cache blob:

```json
{"jsonrpc":"2.0","id":"p1","method":"scope.resolve","params":{"scopeId":"scope1","source":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"docs"},{"encoding":"utf8","value":"guide.md"}]},"reference":"images/a.png","purpose":"asset"}}
{"jsonrpc":"2.0","id":"p1","result":{"kind":"workspace","file":{"workspaceId":"w1","rootId":"root1","segments":[{"encoding":"utf8","value":"docs"},{"encoding":"utf8","value":"images"},{"encoding":"utf8","value":"a.png"}]},"fragment":null}}
```

Broker stats and reads the asset with scopeId; an escaping symlink/encoded
traversal returns permissionDenied. `next.md#usage` navigates within scope and
records location/fragment; an HTTPS link is external, opened only by user action.
The renderer receives no credential or general filesystem handle. Cache
expiry, reopen validation and the refresh/edit generation race are client
behavior in [client editing](client-editing.md); none of those transitions
mutate daemon workspace state until explicit Save.

## Conformance fixtures

Each named fixture is a message sequence under
`app/crates/scryne-protocol/fixtures/`, decoded and re-encoded by the protocol
crate's tests and replayed against a daemon by the slice that implements it.

| Fixture | Rule it checks |
| --- | --- |
| `input-refusal-takeover` | Refused byte, takeover, then delivered input at the next offset |
| `input-refused-beyond-window` | More than `terminalInputQueueBytes` refused, then delivered input; the window never closes |
| `input-short-write` | A short PTY write: delivered prefix, refused remainder, stream failed |
| `input-loss-before-report` | Connection lost between PTY write and report; the bytes are uncertain |
| `input-coalesced` | Adjacent delivered ranges merged within `inputCreditCoalesceMs`; refused never merged |
| `save-two-roots-one-file`, `save-case-alias` | Saves through two locations of one native file serialize; the second conflicts |
| `save-through-link-inside-root`, `save-through-link-outside-root` | Replace updates a link's target inside a root and refuses outside |
| `create-over-dangling-link`, `save-link-retargeted` | Create never follows a link; a link retargeted during a save conflicts |
| `read-ranges-one-hash` | Ranges bound to one revision hash the file once; a changed change time conflicts |
| `light-save-pending-record`, `light-save-storage-refused` | The light pending-save record, and the notice when storage refuses it |
| `settings-private-wss` | A listener with `certificateFile` and `keyFile` serves that certificate |
| `session-orphaned` | A session row with `projectId: null` in a snapshot and after `session.move` |
| `watch-rule` | Pattern, `until`, held status, typed lines and an uncompilable rule |
| `focus-two-clients` | Focus from either of two clients suppresses unread; disconnect clears it |
| `request-id-reuse`, `control-flood` | Duplicate request ID closes 1008; control messages past `controlPerSecond` close 1008 |

## Contract index

This index locates the R5 contracts; it is not an implementation acceptance claim.

| R5 contract | Normative sections |
| --- | --- |
| Identity and versions | [Types, identity and evolution](#types-identity-and-evolution) |
| Client profiles | [Client profiles](#client-profiles) |
| Authentication | [Credentials](#credentials), [daemon token command](#daemon-token-command) |
| Requests | [JSON-RPC profile, errors and operations](#json-rpc-profile-errors-and-operations) |
| State synchronization | [Snapshots, subscriptions and shared services](#snapshots-subscriptions-and-shared-services) |
| Workspace services | [Workspace services](#workspace-services) |
| Launch profiles and detection | [Launch profiles and sessions](#launch-profiles-and-sessions) |
| Daemon settings, reload and the Git program | [Daemon settings and environment](#daemon-settings-and-environment), [Git](#git) |
| Terminal lifecycle | [Lifecycle and control](#lifecycle-and-control), [input, control and leases](#input-control-and-leases), [resize admission](#resize-admission-and-passive-views) |
| Terminal reconstruction | [Reconstruction and output](#reconstruction-and-output) |
| Files | [Files and conditional saves](#files-and-conditional-saves), [opening on the host](#opening-on-the-host), [`host.listFolders`](#roots-and-projects) |
| Confined read scopes | [Confined read scopes](#confined-read-scopes) |
| Streams and resources | [Binary streams and bounded scheduling](#binary-streams-and-bounded-scheduling), [limits](#availability-and-resource-limits) |
| Availability | [Connection state machine](#connection-state-machine), [availability](#availability-and-resource-limits) |
| Client editing | [Client editing](client-editing.md) |
