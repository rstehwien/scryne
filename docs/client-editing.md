# Client editing, recovery and previews

This is the normative home for behavior the editor and preview
[client profiles](scryned-protocol.md#client-profiles) implement above the
daemon contract: editor mode, local recovery, hash-first reconnect, merge,
deletion restoration, disposable preview caches, linked resources, HTML
isolation and Mermaid. The [daemon architecture](daemon-architecture.md) assigns
authority and the [protocol](scryned-protocol.md) defines the daemon's reads,
saves, watches and operation outcomes that this policy relies on. A light
client implements only a whole-file save with a side-by-side choice on
conflict; it keeps no draft past Save. The shared client core
implements all of it once, so each UI does not invent its own retries, draft
eviction or conflict rules. The [desktop design](design.md) states the product
requirements these mechanisms satisfy.

## Client-local configuration documents

The TUI's own configuration is a client-local document with an explicit local
identity, not a fabricated workspace file. It uses the shared document editing,
undo, recovery, external-change and save-generation rules through a local storage
adapter. Atomic local saves with external-change checks replace daemon file
operations for this resource type. Workspace files continue to use daemon services.
Opening configuration works without a connected daemon and reuses its document.

Successful explicit saves validate/apply supported settings; invalid saved TOML
keeps the last usable running settings and shows diagnostics. External document
refresh does not apply settings; explicit Reload is required. Before a scoped
Restore defaults, resolve affected Editing draft documents with Save/Discard/Cancel.
Cancel, failed or uncertain saves stop reset. Back up current disk content before
atomic replacement, check for concurrent external changes, and update open views
only to confirmed results. Backup or write failure aborts reset without discarding
recovery. Preserve unrelated settings, credentials, connections, drafts and sessions.
See [configuration editing and defaults](tui-design.md#configuration-editing-and-defaults).

## Document state machine

Tab lifetime is **Temporary / Kept**; presentation is **Source / Preview / Diff**, with **Edit** in place of Preview for a
Markdown file;
document state is **Following file / Editing draft**. These are independent.
Following file replaces the former document-state term “preview”; Editing draft
replaces “edit mode.” Rendered Preview, merge previews and the protocol `preview`
client profile retain their meanings. Saving does not make a Kept tab Temporary
or switch its presentation. See the [TUI design](tui-design.md).

Source and Edit, the formatted view of a Markdown file, use the same document buffer, editing state, undo
and recovery. What is typed in Edit, its comments, replies and checkbox changes are plain-text
source edits, not a separate submission lifecycle. The first change from either
interface protects the base and draft. Opening an editing surface alone does
not change document state. Rendered edits must validate their document generation
and source mapping before mutation; an ambiguous stale target requires a refresh
and retry rather than an edit at an obsolete offset.

Each document stores mode, local generation, base bytes/hash/revision, draft,
remote candidate and pending operations. Views share that document within an
installation. Different devices have independent drafts; handoff requires
Save/export. There is no daemon `editMode`, merge or autosave command.

| Trigger | Local transition |
| --- | --- |
| Open | Following file; validated saved bytes or visibly unvalidated offline bytes |
| First change | Protect base and draft, enter Editing draft, increment generation |
| Undo to base / remote matches draft | Stay edited and retain recovery, even with zero diff |
| Remote hash equals base at the same location | Reuse retained bytes without download/diff; update observed revision; preserve draft and pending outcomes |
| Hash differs in Following file | Conditional fetch and refresh only if location/revision/local generation/mode still match |
| Hash differs while edited | Fetch remote conditionally; offer base/local/remote merge preview without changing draft |
| Explicit Apply merge | Validate preview generation and remote revision; apply undoably and adopt remote as base; overlaps need resolution; later Save still explicit |
| Confirmed Save for current generation | Return the document to Following file, commit recovery transition, release ordinary draft/base/pending copies; file remains open |
| Save for older generation | Submitted generation becomes base, newer edits remain edited and protected |
| Failed/unknown Save | Stay edited, keep draft and operation record; do not close |
| Manual close edited file | Save / Discard / Cancel; Save closes only on confirmed current-generation success; Discard releases recovery explicitly; Cancel stays open |
| Close one shared view | Remove only that view; do not discard recovery used by other views |
| UI shutdown/crash | Keep edited records, pending saves and deletion copies; never implicit Save or Discard |
| Confirmed deletion | Keep open bytes, protect complete available restoration content, label deleted; offer Close or Save and restore |
| Save and restore | Explicit create-if-absent at original location; concurrent recreation conflicts; missing complete bytes disables restore |

<a id="editor-mode-and-local-recovery"></a>

## Editing draft and local recovery

A retrieved file starts in Following file. Its first local change enters Editing draft and protects its merge base before disposable-cache references are released.
A confirmed Save of the current draft returns it to Following file without closing
it. Undoing every change back to the saved base leaves the file in Editing draft
until explicit Save. The same applies when an agent or another UI writes
identical content: a matching hash does not return the file to Following file, discard
its recovery record or resolve a pending save. Editing draft records a local editing
session awaiting explicit Save or close/discard, not necessarily a nonempty diff.
An unresolved deletion retains its separate recovery record and restore actions.
Several views in one client share the document, mode, buffer and recovery ownership.

Hash equality remains a transfer/diff optimization, not proof of byte-for-byte
equality or successful Save. Even an exact local byte comparison after undo does
not change mode automatically. Explicit Save performs the normal revision checks
and writes the intended bytes, or the daemon confirms byte-for-byte equality at
the checked revision before completing a no-op save. A hash match alone cannot
complete that no-op. An unknown earlier save outcome still needs reconciliation;
a new equality observation does not resolve it.

Failed, conflicting or uncertain saves keep an edited draft protected in Editing draft.
A save response for an older draft generation never clears newer edits. Returning
to Following file releases ordinary draft/base recovery data only after the confirmed
saved bytes are available to preview caching and the recovery-state transition
is committed. Existing in-memory undo can remain available; undo that changes
saved content creates a new draft and protects its base again.

| User action | State and recovery result |
| --- | --- |
| Save without closing | Explicit conditional workspace write; confirmed save of the current draft returns to Following file and releases ordinary draft/base recovery data |
| Close Editing draft file | Offer Save, Discard and Cancel to resolve the editing session; warn about discarding unsaved changes when present |
| Save and close | Close only after confirmed save of the current draft; conflict, failure, uncertainty or newer typing keeps it open and recoverable |
| Discard and close | Explicitly release that draft when no other view uses it; return only validated saved bytes to preview caching, never discarded bytes |
| Cancel close | Keep file, buffer and recovery data open |
| Close Following file | No unsaved-change warning; last view starts the idle TTL, or explicitly releases an unresolved deletion-restoration copy |
| Close one of several views | Remove that view only; do not discard shared edits or recovery needed by another view |
| UI shutdown or crash | Preserve Editing draft snapshots and bases, even with no net differences, plus pending saves and deletion-recovery records; saved previews follow disposable-cache restoration rules |

A shared-view close that leaves the document open does not act as Discard for
the remaining views. An explicit file-level close addresses all its views and
uses the table's Save/Discard/Cancel rules.

The core checkpoints local recovery atomically at least every two seconds while
changes continue, not a debounce that postpones forever during typing. A missed
commit deadline is a visible recovery failure, including when storage is slow.
It also checkpoints mode/identity transitions and attempts a final flush during
orderly shutdown. Each record contains workspace, location, encoding, base
bytes/hash/revision, current draft and generation, edited mode, and pending
save/merge or deletion-recovery metadata. Editing draft snapshots remain protected
even after undo removes every difference or an external writer matches the
draft. Only confirmed Save or explicit close/discard releases that editing
session's recovery data. Saved previews have no ordinary draft recovery record.
Undo is client-owned; the contract preserves unsaved text and merge bases across
restart, not an unlimited persistent undo history.

Recovery records use a separate 1 GiB per-installation budget, with no TTL and
no silent eviction. Quota admission includes base, draft, pending-save and
deletion-restoration bytes, plus atomic-write temporary space. Exceeding capacity
or failing a write leaves the last committed checkpoint intact, keeps current
text in memory, shows that recovery is impaired and offers Save/export/free-space
actions. No other draft is deleted to satisfy the quota. A crash may lose edits
since the last successful checkpoint; a reported storage failure invalidates the
two-second recovery bound.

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
        U->>D: Authenticate, query pending save, stat location and compare hash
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

## The TUI's recovery store

`scry tui` keeps the recovery above in one store per user and machine:
`recovery/` in the client state directory (`$XDG_STATE_HOME/scryne` on
Linux, `~/Library/Application Support/scryne` on macOS,
`%LOCALAPPDATA%\scryne` on Windows, or `$SCRYNE_CLIENT_DIR`), readable only
by its user. `scry edit`'s kept copies (`edits/`), transfers' temporary
storage (`transfers/`) and the pending-operation records are separate from
it and never part of it.

**Records.** Every document in Editing draft, or with a save whose outcome
is not known, and every scratch from the moment New scratch opens it, has
one file, `recovery/records/<ID>.record`: a line of JSON
naming the workspace (connection name and ID), the place, the line
separator, the encoding (`utf-8`; the TUI edits UTF-8 text only), the base's
version and length, the draft's generation and length, whether it is a new
file (and the folder its first save makes) or deleted on its host, and any
pending save's operation ID, generation and send time; then the base's
bytes, the draft's text and the pending save's submitted bytes. The place
is a host path, with its location once the workspace's roots said, and the
project its tab belongs to; or, for a draft with no location (a scratch),
a name and a project, with no base or revision, and `hidden` once its tab
is closed (which commits at once). A record is written whole
to a private temporary file and renamed over the last one, so a crash
leaves the last checkpoint or the new one; a temporary file a dead run
left is cleared when the store is next opened.

**Checkpoints.** The event loop checkpoints on every pass with the model's
clock. A state transition commits at once: entering Editing draft, a save
sent or settled, a new base, a rename or move, a deletion. Typing commits
one second after the first change not yet committed, however long it goes
on, so while changes continue no checkpoint is more than two seconds old.
Quitting, and the terminal's input ending, flush every record first. A
`SIGKILL`, a crash or a closed terminal loses only what came after the last
checkpoint.

**Restore.** At launch every record is opened again as a Kept tab in its
project, in Editing draft, whether or not its workspace is connected, and
the status line names what was restored; the header says `restored from
the last run`. The base's revision came from an earlier connection, so the
file is read again first, and a Save waits for that read. When the file
still has the base's bytes the draft saves against the current revision;
when it changed, the document shows `File changed on server · Review
changes`, and Review offers Keep my draft, Take server text and Copy
draft. The TUI computes no merge. A pending save is looked up once
connected and never sent again by itself; a Save as's is kept with the
file it goes to, looked up where it was sent, and once confirmed the
draft or scratch becomes that file. A draft with no location is
restored as it was, with nothing to read and no Review; a hidden scratch is
restored with no tab, listed in its project's Scratch group. When two records
name one document, the newest is restored and the other stays kept until
that one is saved or discarded.

**Release.** A record goes when the document's current generation is
confirmed saved, or when its draft is explicitly discarded: Discard as its
last view closes, Take server text in Review, or Discard scratch…, which
deletes a scratch for good. A confirmed Save as releases the record too:
the scratch, or the edited file's draft, is now the new file, and the
original file keeps its text on its host.
Nothing else deletes one: closing a view any other way (a scratch's tab
closes without asking), switching layouts, quitting and crashing all keep
it. Quitting with drafts asks nothing while they are kept, and never asks
about scratches; it asks when drafts would be lost.

**Budget and impairment.** Records take at most 1 GiB, counting the
temporary copy a write makes. A write that fails, or would pass the
budget, leaves the last checkpoint as it was; the status line says why,
the document's header shows `Recovery impaired · Save or Export draft`,
and the write is tried again each second until it succeeds. Export draft
(Ctrl+K f p) copies the draft's text by the same route as every copy: the
clipboard of the machine `scry tui` runs on, else through the terminal
(OSC 52), else a dialog that shows it to select (020 questions 04, 1,
draft). Quit asks first
while any record is impaired. No record is deleted to make room.

**One instance.** The running `scry tui` holds `recovery/lock` with an
exclusive lock (`std::fs::File::try_lock`), which the system lets go of
when the process ends. Another `scry tui` for the same user and client
state directory finds it taken: it restores nothing, opens every document
read only, refuses New file here, and says `Read only here: another scry
tui on this machine holds the drafts`. `scry tui --snapshot` restores the
drafts it holds the lock for but writes nothing.

Not yet in the TUI: deletion-recovery records for a Following file document
deleted on its host (its bytes stay in memory only), and reporting a commit
that took longer than its deadline on slow storage as impaired.

## Hash-first reconnect and concurrent editing

The shared core retains base bytes/hash/revision, local draft and generation,
and any fetched remote bytes/revision. Each client has its own draft. On
reconnect it stats the location and asks for the current hash before fetching
content or computing a diff. Offline edits are never uploaded automatically.

| Reconciliation | Client behavior |
| --- | --- |
| Equal base/current hash at the location | Reuse retained base bytes without download or diff; update the observed revision binding, preserve local edits, still condition Save on that revision |
| Equal hash but bytes were evicted | Fetch bytes if display/edit needs them; a digest cannot reconstruct content |
| Changed hash, Following file | Conditionally fetch current bytes and automatically reload in Following file |
| Changed hash, Editing draft file | Fetch remote bytes conditionally; compare base/local/remote and offer merge preview, leaving draft and mode unchanged |
| Replaced in place (agent, formatter, `git checkout` wrote a new native file at the path) | Same as a changed hash; the `replaced` watch kind and new native ID are informational, never an identity prompt |
| Current hash matches local draft after an agent or another UI writes | Keep Editing draft and protected draft/base; matching hashes alone do not establish a completed save or authorize recovery release |
| Delete | Preserve available preview bytes or dirty draft/base; show Deleted on host with Close and Save and restore; restoration uses create-if-absent |
| Rename reported with a target | Update location and relative-resource base, retain draft; if the watcher could not pair the rename, the file is deleted at its location and the user chooses a target |
| Access failure / unstable read | Preserve local content and show unvalidated/unavailable state; do not reinterpret failure as empty content |

A revision is bound to the daemon incarnation that minted it, so a base
revision observed before a reconnect is never sent as a Save's expected
revision. A Save asked for before the reconnect's hash check has rebound the
base waits for that check: an equal hash saves against the rebound revision;
a changed hash, or a failed read, reports why and writes nothing, the draft
kept. A save outcome found by lookup after reconnecting is rebound the same
way before the next Save.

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
    D-->>C: Base bytes B
    Note over C: Edit L locally; checkpoint draft and B
    Note over F: Agent or another UI changes saved bytes
    C->>D: Reconnect: stat location and compare hash(B)
    D-->>C: Current hash differs, revision R2
    C->>D: Conditional read at R2
    D-->>C: Remote bytes R, or revision changed
    Note over C: Preview merge B/L/R; explicit undoable Apply merge
    C->>D: Explicit Save, expected R2, operation identity
    D->>F: Recheck then replace under daemon write serialization
    D-->>C: Completed save/revision, conflict, failure or uncertain outcome
    Note over C: Keep recovery until a conclusive outcome
```

The client durably records save operation identity, target, expected revision and
submitted content before transmission. A lost response retains the draft and
queries the operation after reconnect. A known successful save updates the base;
subsequent remote changes are reconciled separately. A known conflict or failure
retains recovery. If the outcome record expired or was lost, compare revision and
hashes and offer reconciliation; matching bytes alone do not prove that this
operation succeeded. Never blindly repeat a save with a new operation ID. New
typing during a save is not marked saved by an older response. The submitted
generation becomes the confirmed base while newer local edits remain dirty.
Closing after Save requires confirmed success for the current draft generation.

## Deleted files

A confirmed deletion from a watch, read/save response or reconnect reconciliation
marks every open view of the file **Deleted on host**. The file stays open with
its available content; deletion never empties the buffer or silently closes it.
A disconnected client cannot infer deletion and continues to label its content
unvalidated until it can reconcile. Permission failures and unstable reads are
not evidence that the file was deleted.

| File state when deletion is confirmed | Available actions |
| --- | --- |
| Following file with complete retained bytes | Close, or Save and restore using those exact bytes |
| Editing draft file, including after undo or matching external changes | Close, or Save and restore using the current draft; preserve the merge base and undo state |
| Following file with missing or partial bytes | Close; show why Save and restore is unavailable until a complete copy is supplied, rather than restoring an empty or truncated file |

Save and restore is an explicit create-if-absent operation at the original
workspace location. It never overwrites a file that appeared there meanwhile;
a competing creation returns a conflict and retains local content for comparison.
The daemon uses atomic no-replace creation/publication, not a separate existence
check followed by unconditional replacement; unsupported storage reports failure.
A missing parent directory, lost permission or unavailable host is a visible
failure, not permission to choose another target silently. Failed or uncertain
restoration keeps the file open and recoverable. Confirmed restoration binds the
new revision and returns to Following file if no newer local edits remain; newer
edits stay in Editing draft. The client reconciles uncertain operations before any
retry, using the same rules as other saves.

Close on a deleted Following file document explicitly abandons its restoration copy when its
last view closes. Close on an Editing draft file retains the Save/Discard/Cancel prompt:
Save performs Save and restore; Discard closes without recreating the file;
Cancel keeps it open. Closing one shared view never discards content still used
by another. UI shutdown/crash is not the explicit Close or Discard action.

While the deletion choice is unresolved, available restoration bytes are held in
the protected recovery store, charged to its finite budget, rather than left to
disposable-cache eviction. This is a deletion-recovery record, not a permanent Editing draft for a saved file. Preserve it across UI shutdown/crash until explicit close,
discard or confirmed restoration releases it. Admission/write failures are
visible and retain available bytes in memory with an export option; already
missing bytes cannot be recovered by pinning a cache entry.

## Preview caches and live refresh

The client cache stores exact saved bytes under workspace, location and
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
| Protected recovery | Separate 1 GiB; no TTL, no silent eviction | Admission failure visible; see Editing draft and local recovery |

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
time expire disposable bytes conservatively; monotonic clocks govern active-run
elapsed time. Recovery drafts are unaffected. Session restoration never pins
previews while the UI is absent.

On reopen, apply expiry/quota eviction first, then stat the location for its
current hash. Matching retained bytes avoid another download, including
back/forward through large documents; changed or missing bytes require a
conditional fetch. Back/forward stores locations, fragments and view positions
independently of cache bytes. Navigation within the workspace uses the same
validation path as opening a file directly, and returning cannot restore an
expired byte snapshot as current content.

Offline retained previews are labeled unvalidated with their last validation
time. Expired/evicted bytes are unavailable offline, rather than replaced with
empty content. Missing embedded resources have individual placeholders.
A preview of a previously edited and saved file follows these same cache rules.
Only an unresolved deletion-restoration copy has separate recovery protection;
it too is unvalidated offline and rechecked on reconnect.

Connected Following file documents subscribe to invalidation and refresh automatically.
The TUI batches display refreshes using the configurable timing policy in
[TUI design](tui-design.md#r6-automatic-refresh-during-agent-edits): 2 seconds
of file quiet, at least 15 seconds between automatic refreshes, and a 30-second
maximum pending wait before attempting refresh. This does not change recovery
checkpoint timing, revision checks, or protection against refresh/edit races.
Every fetch captures location, revision and the local document generation.
Before publishing, the core verifies these still match and that the file has
not entered Editing draft, even if subsequent undo left its bytes unchanged. Editing
during a fetch protects the existing base and draft; the result becomes a remote
comparison candidate, not a replacement buffer. Late navigation/render results
cannot paint into another document. Dropped watch events, reconnect and wake all
trigger hash-first reconciliation.

## Linked documents, HTML and Mermaid

Markdown links and embedded images resolve relative to the source document's
workspace location, never its local cache filename, through the daemon's
[confined read scopes](scryned-protocol.md#confined-read-scopes).
Fragments navigate within a document; workspace links open the target and enter
navigation history. A project's configured roots form the read scope; a
standalone file uses its explicitly opened directory. Parent traversal outside
that scope, absolute paths outside it and cross-workspace references require
explicit user navigation. Encoded traversal, symlink/reparse escapes and races
are checked at the daemon's opened-resource boundary, not just by the UI's
string normalization.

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

Mermaid fenced blocks render on the client. Target coverage includes flowchart,
sequence, class, state, entity-relationship, Gantt and pie syntax. Exact coverage
is implementation-dependent after renderer evaluation; the full list is not an
MVP guarantee. The TUI inherits the resource limits below even when its supported
syntax families are a subset. Clients publish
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
