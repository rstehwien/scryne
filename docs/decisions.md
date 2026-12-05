# Decisions and direction

These are current product choices. [Handoff](handoff.md) separates implementation
from target design; [TODO](../TODO.md) holds undecided extensions. The
[architecture](daemon-architecture.md) and [protocol](scryned-protocol.md)
define the headless ADE contract.

## Product and platforms

Scryne is licensed GPL-3.0-or-later. The daemon, the shared client core and `scry` are Rust;
the desktop client's UI framework is not yet selected. Existing agent
harnesses retain their login, subscriptions, models and tools. No Scryne model
service or replacement harness is required. Markdown, Git, attention and
terminals are the core workflow; language services and debugging are optional.

Linux, native Windows and macOS have equal standing for daemon and desktop
architecture. WSL is a Linux environment, not the Windows implementation.
Packaging and real-machine evidence are separate from portability intent.

## Workspaces, clients and sessions

A per-user daemon owns one persistent workspace, its projects, processes,
filesystem/Git/search services, watches, status and attention. Independent
daemons do not communicate. Clients own interaction, layout, buffers, undo,
merge presentation and local recovery; they may connect to several daemons.
Multiple clients can use a workspace simultaneously.

UI closure, a hidden terminal and transport loss do not end processes. An empty
daemon runs until explicitly stopped. Manual/on-demand startup is supported;
automatic service startup is opt-in. Sign-out survival requires a configured,
tested deployment. Reboot/container shutdown does not preserve live processes.
Reattachment, restarting a process and resuming an agent conversation are
separate actions. Upgrades never silently replace active work.

Passive viewing/reconnecting never acquires terminal control. Deliberate input
atomically acquires a free terminal; occupied takeover is explicit. Ownership
expires five seconds after last accepted input or deliberate resize and releases on disconnect.
Uncertain input is never replayed. Exit status and unresolved attention persist;
final output has a 24-hour, 1 GiB retention ceiling and visible eviction marker.

## Connections and authority

Every route uses WebSocket/JSON-RPC 2.0 application semantics, including local,
SSH, Tailscale/private WSS and Docker/Podman. Loopback WSS is the default.
`scryned token new` on the daemon host mints the first labeled token; there is no
separate bootstrap secret or loopback exception. Authenticated clients issue
labeled, independent, individually revocable tokens with the user's full authority. Loopback reachability or private-network membership grants no authority.
Browser origins, TLS trust and daemon authentication are separate checks.
Phone access needs neither public hosting nor a desktop helper.

Daemon settings/state use `scryned`; client settings/layout/recovery use `scryne`
or that client's namespace. Preview content gets neither credentials nor a
command bridge. Arbitrary execution already held as the daemon user is outside
the same-user security boundary.

## Projects, layout and attention

Projects are loose collections; a user-created project needs a folder, file,
agent or terminal, but no repository or prescribed workflow. Each session
belongs to its project. Shared folders do not require duplicate listings or
watches. Closing a project never silently ends running sessions or loses edits.
Focus mode narrows client tabs; the Inbox continues to show all attention.

Projects and Inbox default left, agents/files center, terminals bottom. Panels
can move and split; the native Browser Preview is the right-dock exception.
One file panel is reused by default; extra views explicitly share its document.
A Temporary document tab becomes Kept on editing or Keep open; saving never makes it Temporary again. TUI terminals and agents are kept session views, not replaceable document tabs. See [TUI design](tui-design.md). Closing a running
terminal tab hides it; End session is separate.

The Inbox lists attention, not every working or idle session. A Done row remains
until new input, resumed work or dismissal. Viewing clears unread, not a blocked
condition. In-band reports are display evidence, never authorization to execute
commands. Hooks require explicit installation with a displayed settings diff.

## Files and editing

Saved files remain in the daemon environment. Clients compare exact-byte SHA-256
before transferring content, then use identity/revision checks for reads and
saves. Equal hashes do not prove identity or complete an unknown save.
Non-cooperating filesystem writers limit compare-and-replace guarantees.

Files open in Following file. Local changes enter Editing draft; undo or identical external
content keeps Editing draft and recovery. Confirmed explicit Save returns the current
generation to Following file; newer edits remain edited. Manual edit closure offers
Save/Discard/Cancel. UI shutdown preserves recovery without implicit Save or
Discard. Drafts/bases checkpoint at least every two seconds, with visible failures
and no silent eviction, and stay on their originating client. Handoff uses Save
or export. External changes offer an explicit undoable three-way merge.

Deleted files retain available restoration bytes and offer Close or Save and
restore. Restoration is create-if-absent and cannot overwrite a replacement.
Preview caches have finite idle TTLs and quotas separate from protected recovery.
Markdown links/assets resolve in workspace coordinates; Mermaid rendering is
bounded and isolated. Comments are ordinary Markdown blockquotes, inserted
without rewriting untouched text; no separate annotation store is required.

## Git, launch environments and dependencies

Git operations run through the Git CLI in the owning environment. Uncommitted,
untracked and unpushed work needs review; ignored files are excluded from Git
counts but open-file changes still surface. Git writes require explicit action;
commit/merge/push policies remain the developer's. Worktrees provide separate
checkouts, not credential isolation. Their default-selection policy remains a
backlog decision.

Launch profiles are user data. Failed sandbox launch never retries on the host.
Container paths belong to the container; equal host/container mount spelling is
a deployment convenience, not a protocol assumption.

Dependencies must be compatible with GPL-3.0-or-later, include required notices
and be validated against the pinned integration; `cargo deny check licenses`
enforces the allowed licenses in `app/deny.toml`. Fresh and Zed are references
for Scryne's own crates, not dependencies: Zed's crates are built for Zed on
GPUI and Fresh's for Fresh, and adopting them would mean working around their
architecture. Their code may be adapted: keep its copyright notice and name the
source repository and commit in a comment where it lands. Git and terminal
integrations remain behind replaceable boundaries.

## Embedded browser

A desktop client's Browser Preview is a dedicated right-dock surface. Engines
start on demand and hidden media pause.

For daemon-backed workspace previews, the target is isolated rendering with
scoped broker reads and explicit external navigation, as defined in the protocol.
Browser tabs, design inspection and broader formats remain separate backlog items.

## Coordinated protocol versions and initial Git scope

Require exact matching protocol major/minor versions between clients and daemons.
There are no application capability lists, negotiated optional extensions or
backward-compatibility paths. Update clients and daemons together when the protocol
changes; incompatible workspaces show update guidance while local recovery and
configuration remain accessible. Git is read-only initially; writes are deferred
to a coordinated protocol revision. Terminal-emulator negotiation remains separate.

A deliberate resize may atomically acquire a free terminal, but cannot take
control from another client. Passive clients never compete for size. A terminal
has one view per client instance; opening it again reveals that view.
