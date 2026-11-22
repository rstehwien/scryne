# Scryne UI and daemon architecture

## Current design scope

This is the target architecture for
[012-scryned-design](../specs/012-scryned-design-spec.md), not a description of
shipped behavior. Phase 01 has established the boundaries below; lifecycle,
control interaction, enrollment and recovery policies still need the explicit
decisions in [questions 01](../specs/012-scryned-design-questions-01.md).
Their recommendations are not requirements until answered.

The wire reference belongs to Phase 02. Runtime implementation, conformance
tests and the major UI migration belong to a subsequent cycle. `scry` exercises
daemon services before that UI migration, and an independent second-language
client checks that the protocol can be implemented without Rust internals.

## Workspace model and clients

`scryned` is a persistent, rootless headless ADE for one developer. It owns
operations and authoritative state in its execution environment. Existing agent
CLIs retain their own authentication and execution policy; they run inside
daemon-owned terminal sessions rather than a new Scryne agent harness.

| Term | Meaning |
| --- | --- |
| Workspace | The environment managed by one per-user daemon on a host or inside a container, containing multiple projects |
| Workspace identity | Persistent identity distinct from endpoint, connection route and current daemon process |
| Project | A named grouping of folders, repositories and terminal/agent sessions in a workspace |
| UI window/layout | Presentation of resources from one or more workspaces |
| Client instance | One connected UI or CLI instance; several may belong to the same developer |

Several clients may connect to one workspace concurrently. Each client may also
connect to several workspaces. They need not share an operating system. Linux,
Windows and macOS are native targets; WSL is an additional environment, not
Windows support. Browser and phone clients use the same application protocol;
a phone application is not a delivery requirement for this cycle.

```mermaid
flowchart LR
    L["Laptop UI"]
    D["Desktop UI"]
    P["Other client, including a phone"]
    W["Desktop scryned workspace"]
    E["EC2 scryned workspace"]
    C["Container scryned workspace"]
    L <-->|WebSocket / JSON-RPC| W
    D <-->|WebSocket / JSON-RPC| W
    P <-->|WebSocket / JSON-RPC| W
    L <-->|WebSocket / JSON-RPC| E
    L <-->|WebSocket / JSON-RPC| C
```

Daemons do not communicate with one another. A client's combined view does not
imply replicated files, cross-machine transactions or shared daemon storage.
Paths are interpreted in the owning workspace's OS and namespace. A client
cache path never replaces a remote file's identity.

## Authority and implementation boundaries

| Component | Owns | Does not own |
| --- | --- | --- |
| Daemon | Projects, session processes, launch resolution, terminal state/output retention, Git, search, listings, file I/O, watches, status and attention | UI layout, rendering, editor keystroke processing or unsaved editor buffers |
| Presentation client | Rendering, input, layout, buffers/undo, local draft recovery, conflict/merge presentation | PTY lifetime, authoritative filesystem writes or independent workspace operations |
| Shared client core | Connection and synchronization states, request outcomes, attach/reconnect bookkeeping and protocol recovery | OS processes, rendering or independent authority over daemon state |
| Connection adapter | Establishing and maintaining authenticated access; helper lifetime | Long-lived agent or terminal ownership |
| Platform adapter | Native terminal/process containment, service lifecycle, filesystem/watch and credential-storage mechanisms | Different application semantics for each OS |

The shared client core remains independent of I/O and the UI framework, as
accepted in [011 questions 02, Q19](../specs/011-scryned-questions-02.md).
Independently written clients may implement the same documented state machines.
Local work uses the same service boundary as remote work, so local UI shortcuts
cannot bypass save/conflict rules or process ownership.

Status and unread acknowledgments are shared across a developer's clients.
This is already decided in
[011 questions 01, Q9](../specs/011-scryned-questions-01.md), not a new
multi-user authorization problem. Layout and local drafts belong to their
clients. Revision and event ordering rules for shared changes belong in the
protocol reference.

## Connection and trust boundary

All clients use WebSocket and JSON-RPC 2.0. Local, SSH, Tailscale and
Docker/Podman routes provide access to that contract; they do not introduce
different RPC dialects. The design of route helpers must account for browsers
that cannot launch local SSH or container commands. A helper's exit must not
end daemon sessions.

WebSocket supplies message framing; JSON-RPC supplies request, response and
notification conventions. Scryne still specifies capabilities, operation
outcomes, subscriptions, binary streams, cancellation, resource bounds and
recovery. These are application responsibilities, not properties obtained by
changing the transport. See [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455.html)
and the [JSON-RPC 2.0 specification](https://www.jsonrpc.org/specification).

An authenticated client has the daemon user's authority. The listener defaults
to loopback; remote access is deliberate and protected. Authentication identity
is separate from client IDs and terminal control ownership. Browser-origin
validation accompanies authentication; network reachability alone is not a
credential. Credential enrollment and direct endpoint exposure remain Q5–Q6.

The threat model includes unintended local/network clients, untrusted web
content, malformed messages and resource exhaustion. Defending against arbitrary
code already executing as the same OS user, or administering multiple developers
inside one daemon, is outside this model. Preview content gets scoped resource
access rather than the authenticated daemon command channel.

## Persistence boundaries

Closing or crashing a UI and losing its connection do not stop the daemon or
its sessions. Reconnection recovers authoritative state before resuming
interaction. A reconnect never blindly resends terminal input whose delivery
is uncertain. Authentication, synchronization and control ownership are
separate states, so a connected viewer is not automatically ready to type.

Workspace identity persists independently of a daemon incarnation. Persisted
metadata does not recreate a live process. The separate terminal-holder process
was deferred in [011 questions 01, Q7](../specs/011-scryned-questions-01.md);
this phase does not silently add crash-transparent daemon replacement. Daemon
failure, host reboot and container shutdown can end live sessions. No upgrade
stops or replaces active work without the developer's explicit action.

Idle lifetime and OS sign-out guarantees remain Q1–Q2; completed-session
retention remains Q4. Terminal takeover interaction remains Q3. The protocol
reference will make conditional control acquisition atomic at the daemon,
separate from an explicit takeover, and define stale-input and resize handling.

## Editing and local recovery boundary

Authoritative saved files reside in the daemon's environment. Clients fetch
content to edit locally with immediate input and undo. Agents may change those
files directly; they need not use a Scryne API. The client retains base content
and revision, its current draft, and the latest remote version for comparison.

```mermaid
sequenceDiagram
    participant U as Client editor and recovery cache
    participant D as scryned file service
    participant A as Agent in the workspace
    U->>D: Read file and revision
    D-->>U: Base content and revision R1
    Note over U: Edit locally; persist recovery draft
    A->>D: Filesystem change observed by watcher
    D-->>U: File invalidation
    U->>D: Fetch current content
    D-->>U: Remote content and revision R2
    Note over U: Compare base, local and remote; resolve merge
    U->>D: Save resolved content, expected R2, operation ID
    D-->>U: Saved revision, conflict, or recoverable operation outcome
```

The watcher arrow represents observation of a direct filesystem write, not an
agent RPC. Cache autosave preserves a draft locally; it is not a remote save.
Client crash recovery and moving to a different device are different workflows.
Q7–Q8 settle the cache guarantees and device handoff. Q9 settles when a clean
three-way merge updates a dirty buffer. Conflicting edits require presentation
of the versions and explicit resolution before saving.

Each save checks the expected revision and has a recoverable operation identity.
A lost reply is not proof of either success or failure. Filesystem notifications
can be missed, so reconnect and save require reconciliation with current state.
Serializing daemon-originated writes does not serialize non-cooperating agent
writes; the final check/replace race requires a stated detection and recovery
policy rather than a universal atomic-save claim.

## Historical design and research

Everything below this heading is retained historical material from the
November 8–10 discussions, including proposals and source observations that
predate spec 011. It is not the current target contract or evidence of current
implementation. The sections above and spec 012 take precedence; Phase 03 will
reconcile other project documents. Historical anchors remain for existing links.

## Product direction and framework choice

Scryne is a low-friction ADE bringing existing CLI tools, a minimal editor,
documents, previews, Git review and attention into one workspace. Opening work
does not require a new worktree, task board, agent configuration or repository
index. Agent CLIs retain their authentication, model choice and execution policy.
Work projects may span many repositories; research and non-Git work also count.

The owner preferred GPUI's appearance and the trial's lower resource use.
The Electron prototype's appearance was a property of that implementation;
Orca later showed that an Electron ADE can look good. Zed is more IDE-focused
than desired; Orca's setup/workflow felt less direct. Tauri's different native
webviews remain an unwanted testing burden. Keep GPUI for now, add web/media
previews, and accept XWayland on Linux if needed. Isolate the durable workspace
backend so a future Electron or other UI remains possible without rewriting
process management.

Owner direction, 2026-11-10: the goal is a UI without compromises (every file
type with suitable edit, view, diff and WYSIWYG editors, a full browser, and
free arrangement of everything). The owner is not committed to a language or
framework for either the UI or the daemon. The split matters mainly for remote
work and for keeping work alive while the UI is down; being able to replace the
UI is a secondary benefit. See [VSCodium, REH and Paseo](#vscodium-its-remote-extension-host-and-paseo-2026-11-10)
for what that goal means for the choice of UI.

The horizontal artifact is undiagnosed and might depend on the owner's Linux
graphics setup. It is not proof of GPUI's general unsuitability, an AMD hardware
failure, or excessive agent output. The existing terminal already coalesces
redraw wakeups. XWayland embedding compatibility and an artifact fix are separate
claims requiring separate evidence. Mac client operation is an alternative
deployment, not proof that the Linux problem is fixed.

HTML is now ordinary work: Audio Studio and Cybergyre use agent-generated
mockups, often self-contained but sometimes with relative assets or CDN code.
Markdown uses Mermaid frequently, plus occasional images and links to other
Markdown files. The largest linked Markdown collections are at work and local
to the Mac. These observations guide priorities without assuming every document
is one standalone file.

## Ownership and topology

A workspace identifies an execution environment owned by a rootless daemon:
the local machine, an SSH machine or a running container. More precisely, daemon
state belongs to the user in that environment; different users do not share an
unprotected machine-global process/socket. One UI can connect to several
workspaces, including local, and a daemon may eventually serve several UIs.

```mermaid
flowchart LR
    U["Scryne UI<br/>Layout, editing, rendering"]
    T["Connection<br/>Local socket, SSH, Docker/Podman"]
    D["scryned<br/>Projects, PTYs, files, Git, attention"]
    A["Shells and agent CLIs"]
    U <-->|Requests and updates| T
    T <--> D
    D <--> A
```

| Owner | Responsibilities |
| --- | --- |
| Daemon | Projects, launch profiles as executed in that environment, PTYs/processes, session identity/status, output retention, file I/O, listings/watches, Git status/diff operations, workspace subscriptions |
| UI | Windows/layout, project focus and pins, local editor buffers/undo/cursor, viewer rendering, input, cached downloaded files, conflict/merge presentation, notifications |
| Shared protocol/domain crates | Stable IDs, requests/events/errors, file revisions, session metadata, capability/version negotiation; no GPUI entities or theme types |
| Connection helper | Opens or bridges a byte stream; owns no long-lived agent process |

The split does not imply moving language-model orchestration into Scryne. Rust
helps implement ownership and bounded work, but process survival comes from the
chosen lifecycle. It does not follow automatically from the language.

```mermaid
flowchart TB
    M["Mac Scryne UI"]
    L["Mac scryned<br/>Local work projects"]
    R["Ubuntu scryned<br/>Development projects"]
    C["Container scryned<br/>devbox projects"]
    E["EC2 scryned<br/>Headless projects"]
    M <-->|Local socket| L
    M <-->|SSH bridge| R
    M <-->|Docker or Podman bridge| C
    M <-->|SSH bridge| E
```

The intended machines are the Ubuntu development desktop, personal Mac mini,
work Mac laptop, future headless work EC2 machines, and the work Mac's devbox.
The Mac mini could run the UI against Ubuntu over SSH instead of remote
desktop, which currently draws badly and sometimes repeats characters. Files,
sessions, agents, diffs and Git status should feel consistent across targets.

## Lifecycle and persistence

The first UI starts the local daemon if none is running, then connects. Closing
the window or losing the transport detaches the UI; sessions keep running like
`emacsclient` against `emacs --daemon`. Reopening attaches to existing session
IDs and processes. There is an explicit daemon-stop action in both UI and CLI,
showing which sessions it will end. Closing a panel never implicitly kills a
session.

A daemon needs an independently supervised or deliberately detached lifecycle,
not just a foreground child of the GUI or SSH helper. Decide user-service
integration on Linux/macOS and behavior at logout/suspend. Rootless describes
permissions, not survival across logout. Container shutdown, daemon failure and
host reboot can end live processes; persisted metadata or conversation resume
does not recreate a running PTY. Reconnection, process restart and agent
conversation resume remain distinct operations.

Remote projects leave the active Projects list on disconnect and return on
reconnect, following the owner's earlier direction. Their identity and cached
UI state are retained. Dirty offline buffers must remain accessible with a
disconnected indication; hiding projects must never discard those edits. A later
spec must settle the exact offline surface and local recovery persistence.

Use workspace IDs as well as paths. `/src/project` on Ubuntu and `/src/project`
in a container are different locations. Name the host/environment visibly when
paths collide. Rename the current window-level `Workspace` concept and
`workspace.json` as appropriate; reconcile the older “one Scryne” launch rule
with one daemon per environment and potentially multiple UI clients.

## One protocol, several transports

The protocol is framed, bidirectional and multiplexed by request, session and
subscription IDs. Terminal bytes are payloads, not newline-delimited commands.
Version/capability negotiation distinguishes a compatible connection from a
binary mismatch. Logging goes to stderr, never into protocol stdout.

| Transport | Proposed connection, not an implemented CLI | Lifetime |
| --- | --- | --- |
| Local | User-owned Unix socket; named pipe on Windows later | UI connection can end independently |
| SSH | `ssh -T host scryned connect --stdio`, bridging to a remote daemon socket | SSH helper can end; remote daemon remains |
| Docker | `docker exec -i container scryned connect --stdio` | Helper is transient; container daemon remains |
| Podman | `podman exec -i container scryned connect --stdio` | Same protocol and separation |

The bridge ensures a daemon exists through an explicit startup mechanism; the
stdio process is not itself the persistent daemon. Do not allocate a transport
PTY (`-t`): the daemon allocates real PTYs for individual shells. Authentication
uses the existing SSH/container access plus local socket permissions and peer
validation. No public unauthenticated TCP service is required. Decide how helper
and daemon binaries are installed, architecture-matched and upgraded without
killing active work. A mismatch must not trigger a silent daemon restart.

Attach to the owner's existing devbox first. Building containers from
`.devcontainer/devcontainer.json`, Podman-specific management and remote
container recipes can follow. Transport support does not require Scryne to
become a container lifecycle manager. A container agent naturally uses container
paths, addressing the host-cwd/devbox mismatch without assuming shared mounts.

Control messages and terminal input need priority over bulk files/media. Use
bounded queues, cancellation and fair scheduling; if one stream cannot provide
adequate latency, separate bulk channels under the same protocol. A slow or
disconnected UI must not leave an agent blocked indefinitely on its output.

## Terminal streaming and reconnection

The daemon owns each PTY, process lifetime and terminal dimensions. The UI sends
input and resize messages and receives output/status. Pixels are rendered
locally; no remote desktop image stream is required.

The proposed first design retains a headless terminal model and bounded
scrollback on the daemon, using the existing Alacritty parser where feasible.
On attach, a client receives a consistent checkpoint and subsequent sequenced
updates. Decide whether the wire format carries screen/cell deltas or a complete
emulator-restoration encoding plus raw bytes; neither GPUI objects nor
`alacritty_terminal` internal structs should become the permanent wire API.

```mermaid
sequenceDiagram
    participant UI as Local UI
    participant D as Persistent daemon
    participant P as PTY and agent
    UI->>D: Attach session ID, known output sequence
    D-->>UI: Checkpoint at sequence N, dimensions and modes
    D-->>UI: Ordered updates after N
    UI->>D: Input bytes or resize
    D->>P: PTY write or resize
    P-->>D: Output bytes
    D-->>UI: Output/state updates and attention
    Note over UI,D: Connection closes; daemon keeps reading PTY
    P-->>D: Further output while UI is absent
    UI->>D: Reconnect and attach same session
    D-->>UI: Retained updates or fresh checkpoint
```

An arbitrary tail of output cannot reconstruct cursor state, alternate screen,
styles, mouse modes and full-screen TUIs. Checkpoint/update ordering must avoid
lost or duplicated output. When retained history has expired, send a fresh
checkpoint with an explicit history limit. Bound memory per session and globally;
coalesce rendering notifications without silently dropping arbitrary terminal
control bytes. Decide persisted scrollback limits separately from live state.

Start with one controlling UI per terminal; extra views can be read-only until
input ownership and resize arbitration are designed. Two windows must not
continually resize one PTY to different dimensions. Do not blindly resend
unacknowledged keystrokes after reconnect: duplicated input could run commands
twice. Settle input acknowledgments and loss reporting explicitly.

Attention processing lives with sessions so hooks/watch rules continue without
the UI. Hooks discover the current endpoint rather than capturing an obsolete
socket. The UI renders attention separately from unread state; decide which
acknowledgments are shared and which are per client before supporting several
clients fully.

## Local editing of remote files

The owner's model is download-on-open, edit locally and push-on-save. Local
buffers supply immediate editing, undo, highlighting and preview. The remote
filesystem remains authoritative for agents and saved files. A cache is not a
second project checkout or a mandatory whole-repository synchronization scheme.

| Document state | Purpose |
| --- | --- |
| Workspace ID and remote path | Stable identity; never confused with cache path |
| Base contents and revision | What the local edit began from |
| Local buffer | Current user edits and local undo state |
| Latest remote contents/revision | External/agent changes and merge input |
| Optional local materialized path | External tools and viewers requiring a filename |

Read/list/watch/save operations go through a filesystem service boundary. Local
projects may optimize through local paths while preserving the same save and
conflict semantics. A daemon on another machine cannot literally hand the UI a
valid local filename; it supplies content/identity and the client's cache
materializes it. Preserve BOM, line endings, final newline and supported file
metadata through this boundary.

```mermaid
sequenceDiagram
    participant UI as Local editor
    participant D as scryned file service
    participant A as Remote agent
    UI->>D: Read file
    D-->>UI: Base contents and revision R1
    Note over UI: Edit local buffer
    A->>D: Filesystem changes observed by watcher
    D-->>UI: Remote revision R2 notification
    UI->>D: Save edited contents, expected R1
    D-->>UI: Conflict, latest contents and R2
    Note over UI: Three-way merge of base, local and remote
    UI->>D: Save merged contents, expected R2
    D-->>UI: Save result and new revision
```

The agent writes the filesystem directly; the diagram's watcher message is not
an assumption that agents call a Scryne API. A clean buffer can reload a remote
change. A dirty buffer retains both versions and presents a three-way merge.
Recheck revision at save, including after a merge. Deletion, replacement,
rename and permission failure need explicit outcomes. Never silently treat a
failed remote save as successful because the local cache was written.

Serialize Scryne-originated saves and use temporary-file/replace writes where
appropriate. Ordinary filesystem APIs do not offer a universal compare-and-swap
against arbitrary, non-cooperating agent writes: watcher events plus an atomic
rename alone do not eliminate the final race. Preserve recovery copies and
specify detection/recovery behavior; investigate cooperative locking only where
the environment supports it. Do not promise perfect concurrency control.

Offline edits remain local. Reconnect fetches current remote revision before
offering save/merge; it does not blindly upload a queued stale buffer. Saving
should be idempotent or carry an operation ID so an interrupted acknowledgment
does not make the client guess whether the write succeeded. Disk cache quotas,
unsaved-buffer recovery and retention of sensitive work files need explicit
policies in the future spec.

## Multi-file previews, media and agent context

Both HTML and Markdown may resolve additional resources. Resource resolution
uses the original workspace/path or URL as its base, not an arbitrary cache
directory. Request/cache linked CSS, scripts, images and documents lazily while
preserving relative paths, MIME types and revisions. Local work Markdown should
retain its fast direct access. Remote linked Markdown opens another document
with the same workspace identity. Mermaid rendering is a separate capability
question; this architecture does not assert it is already implemented.

Saved and unsaved previews need explicit semantics. Later live previews could
overlay dirty buffers on the resource service; no design should accidentally
publish unsaved edits to the remote project or make every linked resource
appear current when it is cached. HTML scripts receive scoped resource access,
not access to the daemon's privileged session/file command channel.

Remote dev-server URLs need port forwarding/proxying: the Mac's `localhost` is
not Ubuntu's or a container's. Large media needs bounded range reads for seek,
cancellation and prefetch, separated from latency-sensitive terminal traffic.
Viewers stay on the UI machine, so codecs/WebGL use that client's capabilities.

External applications can open a downloaded local copy. Write-back from an
external editor, especially a binary editor such as Blender, needs a later
explicit save/conflict workflow; opening a cache copy alone is not remote save.
Start with clear source identity and read-only/external-copy expectations.

Human rendering and agent access are different contracts. Agents already read
files where they execute. Later context handoff can include file identity and
revision, selection, schema, extracted text, media metadata/time ranges or a
browser URL/screenshot. Derived data is labeled. Browser automation is not
provided merely by embedding a webview.

### Serving previews from a daemon (2026-11-09)

Proposal from the owner's question of whether the daemon would run a web
server pushing pages to the UI. It would not. Webviews are native views in the
UI's window, so they live in the UI process, and the page pulls what it needs.

- **Keep the UI's loopback server.** Spec 009 already serves local pages from
  a loopback HTTP server in the UI, with a per-run token, an access root and
  Range requests (`app/src/panels/browser/local.rs`, `stream.rs`). For a
  remote project the same server answers each request by asking the owning
  `scryned` for the file. That is a file read by workspace ID and path, with an
  optional byte range, on the bulk channel so terminal input keeps priority.
  Cache by workspace, path and revision; Reload asks again.
- **Why not an HTTP server in the daemon.** It would need a port forward per
  daemon (awkward through `docker exec` bridges) and a second copy of the
  access rules. Fetching through the protocol reuses the existing origin,
  token and access-root checks. The daemon still enforces the project root
  itself rather than trusting the UI's path.
- **Media.** Range reads give seeking without copying a whole file. Bounded
  prefetch and cancellation come with the bulk channel.
- **Dev servers are different.** A remote `npm run dev` page uses WebSockets
  for hot reload, so file reads are not enough. It needs a TCP tunnel: the
  daemon connects to `localhost:<port>` in its own environment and carries
  the stream over the protocol, like `ssh -L` but also working inside a
  container. This joins the port-detection idea taken from Orca (item 9 of
  the [candidate combination](#candidate-combination-for-scryned)). The browser then loads `http://127.0.0.1:<local port>` on the UI
  machine.
- **Markdown, images and Mermaid** keep rendering in the UI from bytes fetched
  through the same file service, as linked resources above.

### Design mode

Orca's Design Mode lets the user click an element in its browser and send the
element's HTML, styles and selector to an agent. Scryne can do this without the
daemon, since the webview is in the UI:

1. An explicit toggle injects a picker script that highlights the element
   under the pointer.
2. A click collects the element's outer HTML, computed styles, a selector and
   the page URL.
3. Scryne copies that to the clipboard or pastes it into a chosen agent
   terminal. For a remote agent, that is ordinary terminal input over the
   protocol.

The browser already runs scripts and reads results back
(`evaluate_script_with_callback` in `app/src/panels/browser/native.rs`), and
wry also offers a message handler from the page. Spec 009 R3.5 gives pages no
privileged bridge; design mode is a narrow exception: active only while toggled
on, one message type, a checked payload, no commands. Element screenshots
depend on engine support not yet checked; start with HTML, styles and selector.

### More than one browser or media view

Spec 009 has one Browser Preview in the right dock (owner's Q1 decision,
accepted "for now"), and the code assumes it: one active page in `native.rs`,
one parked page reused on Linux, and a loopback server that serves only what
that browser shows. None is a hard limit; wry can host several webviews. The
constraint is that a native webview sits on top of GPUI, so it cannot be
partly covered, clipped by a dragged tab or layered under a menu.

Owner direction (2026-11-09): prefer **browser tabs inside the right-dock
Browser Preview** to separate windows, which are disliked but not ruled out.
Focus mode must keep working: it keeps the owner focused on one project.

Tabs inside the one panel fit the native-view constraint, because only one
webview is visible at a time and the tab strip is GPUI chrome above it:

- **Ownership.** Each tab belongs to the project it was opened from, as the
  browser does today. In focus mode the panel shows only the current project's
  tabs; switching projects hides the others without navigating or reloading,
  and returning restores them. A project with no tabs shows no browser.
- **Hidden tabs.** A hidden tab's webview is hidden, not destroyed, so its page
  state survives; its media pauses, as R4.5 already requires. Many hidden pages
  cost memory (a web process each), so set a limit or unload long-hidden tabs
  and reload them when shown.
- **Code changes.** Replace the one active page in `native.rs` with one page
  per tab. The loopback server serves for each open tab, with that tab's
  access root, instead of only what the one browser shows. On Linux, tearing a
  page down still leaks WebKit render buffers, so closed tabs need a small pool
  of parked pages for reuse rather than the single parked page today.
- **Routing.** Opening a file or URL reuses a tab already showing it in that
  project, otherwise opens a new tab; the address bar can replace the current
  tab's page.
- **Trade-offs to decide.** Tabs show one page at a time, so two pages cannot
  be compared side by side; that still needs a second window or a browser in an
  ordinary group. R4.5 pauses media when hidden, so audio in a background tab
  stops on a tab switch; background listening would need an exception to it.

Other options remain for later: separate preview windows (suit a second
monitor and avoid overlay problems), the Markdown-style Source/Preview toggle
the owner wants, and browsers in ordinary tab groups. The toggle and ordinary
groups need clipping and hide-while-obscured handled wherever the view is
placed, within GPUI Kit's webview overlay limits.

### How an Electron UI compares (2026-11-09)

These constraints come from native webviews sitting on top of a GPUI window.
In Electron the UI is itself a Chromium page, so an embedded browser can be
part of it. Observations from Orca v1.4.214 (commit `9d0110a9`, source read,
not run):

| Constraint in Scryne | In Electron |
| --- | --- |
| Native view cannot be overlapped or clipped; hidden while menus and dialogs are open | Orca enables the `<webview>` tag (`webviewTag: true` in `src/main/window/createMainWindow.ts`). It is drawn as part of the UI, so menus and dialogs sit over it and it clips like any element |
| One right-dock browser outside tab groups | Orca has browser tabs per worktree, several browser panes, and links opening as tabs. A Source/Preview toggle is ordinary UI work |
| WebKitGTK and GStreamer on Linux, WKWebView on macOS, codec gaps, X11/XWayland for webviews | Chromium on every platform, with its own codecs; Electron also runs on native Wayland |
| Loopback HTTP server because WebKitGTK plays no media from a custom scheme | A privileged custom scheme can stream files with seeking (`src/main/startup/privileged-custom-schemes.ts`) |
| Design mode needs a picker script and a narrow bridge | Orca has it, and the DevTools Protocol adds viewport emulation |

What Electron does not remove:

- Electron's documentation discourages `<webview>`. Its recommended
  replacement, `WebContentsView`, is a native view over the page with the same
  layering problem. Orca uses `WebContentsView` only for its DevTools dock and
  paints a captured snapshot under overlays while hiding the view, as Scryne
  hides its webview (`src/main/browser/guest-lifecycle/devtools/browser-guest-devtools-dock.ts`).
- Moving a `<webview>` in the DOM reloads it, and remounting a terminal loses
  its full-screen state. Orca keeps both mounted and positions them with CSS
  anchor positioning (comment in
  `src/renderer/src/components/tab-group/TabGroupPanel.tsx`). The panel model
  must be designed around this.
- Pages still need isolation from privileged application messaging (separate
  sessions, sandbox, context isolation). With the whole UI written in web code,
  a mistake costs more.
- Every webview is a Chromium process on top of Electron's baseline; the
  [GPUI trial](../prototypes/gpui-trial/docs/results.md) measured much lower
  memory and idle CPU.
- Process survival, terminal reattach, remote and container transports, and
  file conflicts are unchanged; Orca needs its own daemon for them. In
  JavaScript the reattach serializer exists (xterm's SerializeAddon).

This supports the direction at the top of this document: keep the durable
backend in `scryned` so the UI can be replaced. If browser-heavy work comes to
dominate, an Electron or web client over the same protocol remains possible
without redoing process management. Within GPUI, tabs in the right-dock
Browser Preview are the preferred route to more than one browser.

## Existing seams and migration order

Current source observations, not claims that extraction is already complete:

- `app/src/sessions/terminal.rs` owns a PTY and Alacritty model, but also imports
  GPUI, themes and attention presentation. Separate domain/session services
  from the GPUI adapter before moving process ownership out of process.
- `app/src/documents.rs` already retains original encoding, reloads clean
  buffers, records dirty-buffer conflicts and checks disk before saving. Its
  GPUI editor buffer stays client-side; file access and revisions become service
  operations. Existing conflicts are not yet the full three-way merge UI.
- `app/src/panels/projects/` handles discovery/watching/Git; move reusable
  directory work to daemon services and retain row rendering in the client.
- `app/src/panels/file/preview.rs` resolves local images/links today. Introduce
  a resource boundary here rather than teaching every viewer SSH or Docker.
- Current session IDs, document identity and panel-independent ownership help,
  but process separation still requires explicit serialization and lifecycle.

Proposed sequence for the future spec:

1. Extract framework-independent session/domain interfaces; prove one local
   terminal survives closing/crashing/reopening the UI with its original PID.
2. Move local project/file/watch/Git operations behind the same service boundary;
   retain responsive local editing and existing encoding/conflict behavior.
3. Add SSH transport, negotiated capabilities, local caches and conflict/merge;
   prove disconnect/reconnect without duplicated input or lost dirty edits.
4. Attach existing Docker/devbox and Podman environments; test their real path
   namespaces. Add container build/start management only when needed.
5. Extend remote linked resources, media ranges and dev-server forwarding; add
   multi-client control only after input/resize ownership is settled.

The next spec should choose a bounded first delivery from this sequence rather
than promise every remote feature at once. Representative failure checks include
UI crash, network loss, full output queues, expired checkpoints, concurrent file
edits, missed watchers, incompatible daemon versions and container shutdown.

## Remote terminals in Orca and Zed (2026-11-09)

Code-level reading, prompted by the owner's question of whether to fork Orca
([comparison](comparison.md#fork-or-plugin-instead-of-scryne-2026-11-09)). The
owner intends `scryned` to combine their own ideas above with whatever from Zed
and Orca fits. Sources: Orca v1.4.214 at commit `9d0110a9` and Zed's `remote`
and `remote_server` crates at commit `f0d896f`, both read on 2026-11-09 and
not run. Paths are relative to each repository. Zed's crates are GPL: take
behavior only. Orca is MIT: code reuse needs its notice.

### Zed: a remote server, with terminals that stay client-side

- **Install:** a versioned binary, `zed-remote-server-<channel>-<version>`, in
  a per-user remote directory. The host downloads it from a URL by default;
  uploading over SFTP/SCP is a fallback or an option. Versions sit side by
  side, so a mismatch picks another binary instead of overwriting one
  (`crates/remote/src/transport/ssh.rs`, `ensure_server_binary`).
- **SSH:** system OpenSSH with a ControlMaster. Zed reuses the user's existing
  ControlMaster when `ssh -G` shows one is alive. Configured `port_forwards`
  ride on the connection as `-L`.
- **Lifetime:** the server writes a pid file and listens on three Unix sockets
  (stdin, stdout, stderr) in a per-connection state directory. A `proxy`
  subcommand, run over SSH, bridges its own stdio to those sockets. That is
  the same shape as `scryned connect --stdio`. With `--reconnect` the proxy
  joins the running server; a fresh connect **kills** any existing server for
  that identifier. With no connection for 10 minutes, the server exits
  (`crates/remote_server/src/server.rs`).
- **Protocol:** protobuf envelopes, each with a 4-byte little-endian length
  prefix (`crates/remote/src/protocol.rs`).
- **Terminals:** a remote project's terminal is a local process running
  `ssh -t host exec env … <shell>` through the ControlMaster
  (`build_command_posix`). The emulator is local, and the shell ends when SSH
  drops. Zed does not provide the detached terminal lifetime Scryne wants.

### Orca: a PTY daemon locally and on each host

| Topic | What Orca does | Source |
| --- | --- | --- |
| Starting the local daemon | Forked detached as plain Node. On Linux, wrapped in `systemd-run --user --scope … --collect` when running under the user manager or with linger enabled; otherwise it warns to run `loginctl enable-linger`. Each terminal gets its own scope. On macOS, a signed launchd helper | `src/main/daemon/launch/daemon-launched-child-spawn.ts`, `src/main/daemon/process-scopes/`, `src/main/daemon/executable-host/macos/` |
| Finding the daemon | Fixed paths, not an endpoint file: `daemon-v<protocol>.sock`, with `.token` and `.pid` beside it under the app's data directory. If the path is too long, it moves to a private, owner-checked `/tmp` directory. The hello must carry the token. The socket is bound under a temporary name and then linked into place; an existing one is replaced only after proving the old daemon dead | `src/main/daemon/launch/daemon-spawner.ts`, `src/main/daemon/endpoint/publication/` |
| Upgrades | The protocol version (55) is in the socket name. Old daemons keep running and the app attaches to them through legacy adapters; new terminals go to the current daemon. A stale build at the same version is replaced only when it has no live sessions | `src/main/daemon/providers/routing/daemon-legacy-adapters.ts`, `src/main/daemon/launch/daemon-bundle-staleness.ts` |
| Stopping | `shutdown` and `shutdownIfIdle` requests. It exits by itself only when it has no sessions, no clients and no work in flight, and only during a two-minute window after launch or after retirement was requested | `src/main/daemon/server/daemon-server-lifecycle.ts` |
| Wire protocol | Two Unix sockets per client. **Control** carries newline-delimited JSON requests and replies matched by ID; writes and pause/resume are notifications. **Stream** carries binary frames `[kind u8][len u32]`; a data frame holds JSON metadata (session ID, sequence number) followed by the raw output | `src/main/daemon/protocol/`, `src/main/daemon/transport/framing/daemon-stream-binary-framing.ts` |
| What a session retains | A live `@xterm/headless` emulator per session, not a raw byte ring. Live scrollback is 1,000 rows by default (100–5,000). For cold restore it also keeps `checkpoint.json` plus an incremental `output.log` (up to 5 MB) on disk | `src/main/daemon/emulation/headless-emulator.ts`, `src/main/daemon/sessions/`, `src/main/daemon/history/` |
| Reattach | The snapshot is taken and the client attached in the same synchronous step, so no output falls between them. The snapshot holds the screen and scrollback as ANSI (the normal buffer kept apart while the alternate screen is active), mode sequences, a frame-restore sequence for full-screen TUIs (alternate screen, SGR, cursor, key and mouse modes), cwd and title, and the output byte counter. Stream frames carry sequence numbers so a duplicate tail is dropped | `src/main/daemon/terminal-host/terminal-host-session-create.ts`, `src/main/daemon/protocol/terminal-snapshot.ts`, `src/main/daemon/emulation/terminal-frame-restore-sequences.ts` |
| Input and size | The newest attach takes the session at the daemon. Above it, size goes to the client that last typed deliberately; a reconnecting client stays passive. Input has no sequence numbers; a write whose delivery is uncertain is reported as uncertain and never replayed | `src/main/daemon/sessions/session-input-path.ts`, `src/main/runtime/multi-client-terminal.integration.test.ts`, `src/main/daemon/providers/adapter/daemon-pty-session-input.ts` |
| Backpressure | High and low water marks: 4 MB / 1 MB per socket, 64 KB / 32 KB per session. If a client stalls for 60 s, the daemon stops waiting and drops all but the tail; the emulator stays complete, so the next snapshot fills the gap. A client's pause expires after 5 s, so a lost resume cannot freeze a shell. Background sessions are trimmed to a 512 KB tail within a 2 MB total | `src/main/daemon/transport/stream/`, `src/main/daemon/sessions/session-producer-pause.ts` |
| SSH hosts | A full headless server, `orcad`, installed in an immutable versioned directory under `~/.orca-remote/` with a shared runtime store, uploaded over SFTP. It is launched with `nohup`/`setsid`. The desktop reaches it by WebSocket through `ssh -L`, falling back to a stdio bridge over `ssh` when forwarding is refused. Remote terminals live until they exit, and `orcad` will not idle-exit while any are live. The older relay used leases with a grace period from 60 s to 7 days (0 meant unlimited) | `src/main/managed-server/install/`, `src/main/orcad/orcad-managed-idle-exit.ts`, `src/main/persistence/leasing-ssh-ptys/` |
| SSH transport | The `ssh2` library by default. System OpenSSH is used for ProxyCommand/ProxyJump and security keys, with `ControlMaster=auto`, a private ControlPath and `ControlPersist=300`. Reconnect backs off over 1, 2, 5, 5, 10, 10, 10, 30, 30 seconds, and the ladder resets after a minute connected | `src/main/ssh/system-transport/`, `src/main/ssh/connection/reconnect/ssh-reconnect-ladder.ts` |
| Ports | Reads `/proc/net/tcp` and `tcp6`, then maps socket inodes to PIDs through `/proc/<pid>/fd`. On SSH, the host's `orcad` runs the same scan. Dev-server URLs are also parsed from terminal output. Forwards are `ssh -N -L` processes (or `ssh2` channels), saved per target and restored on connect with backoff | `src/main/ports/`, `src/main/ssh/port-forwarding/`, `src/main/ipc/ssh/ssh-managed-port-forward-restore.ts` |
| Agent hooks | The terminal's environment names an endpoint **file**. Every hook run re-reads it, so a restarted Orca is found after the file is rewritten. While Orca is down, hooks write to a spool that is replayed at startup (up to 1,024 files or 7 days). Over SSH, hooks post to the host's `orcad`, which forwards status only. In-band terminal status (OSC 7501) is the fallback | `src/shared/agent-hook-listener/transport/agent-hook-endpoint-file.ts`, `src/main/agent-hooks/` |

Orca has no Docker transport. Its Cloud VM recipes start a container or VM that
runs `orcad` or exposes SSH.

### Candidate combination for `scryned`

Proposals for the future spec, not decisions. The owner's own model above stays
the frame: emacsclient-style detach, one daemon per environment, local editing
of remote files, and an explicit stop that lists the sessions it will end.

1. **Transport, from Zed:** a `connect --stdio` proxy bridging to a daemon that
   already exists. Versioned binaries side by side under a per-user directory.
   Reuse the user's own OpenSSH and ControlMaster rather than an SSH library,
   which also covers Kerberos, security keys and jump hosts. The same proxy
   works through `docker exec -i` and `podman exec -i`. Do not copy Zed's habit
   of killing the server on a fresh connect, or its idle timeout while sessions
   live.
2. **Lifetime, from Orca:** no idle exit while any session lives. On Linux, a
   `systemd-run --user --scope` per daemon (and per terminal) so closing the UI
   or the SSH session does not take the processes with it; warn when linger is
   off. On macOS, launchd. Inside a container, the container's lifetime is the
   limit.
3. **Upgrades, from Orca:** the protocol version in the socket name. An old
   daemon keeps serving its sessions until they end, and new sessions start on
   the new daemon. This is how "a mismatch must not trigger a silent daemon
   restart" can work without a protocol that never changes.
4. **Reattach, from Orca:** answers the open wire-format question above. Keep a
   headless Alacritty model per session; on attach, send an ANSI restoration
   encoding (normal-screen scrollback, the alternate screen, modes, cursor)
   with the output sequence number, taken in the same step as the attach,
   then sequenced raw output. `alacritty_terminal` has no serializer like
   xterm's SerializeAddon; see [Emulator for the daemon](#emulator-for-the-daemon)
   for crates that have one. Test the choice against full-screen TUIs first:
   it decides whether the plan works.
5. **Two channels:** a control channel and a stream channel, as Orca does,
   satisfy "control and input before bulk output" without a scheduler inside
   one stream. Media and file transfer can get a third channel later.
6. **Backpressure, from Orca:** water marks per connection and per session.
   After a long stall, drop all but the tail and let the next checkpoint heal
   the gap, so a slow UI never blocks an agent. Pauses expire.
7. **Input, from Orca:** never replay a write whose delivery is uncertain;
   report it. The client that last typed owns the size. This matches the
   one-controlling-UI rule above.
8. **Hooks, from Orca:** the endpoint file (already idea 1 in the
   [comparison](comparison.md#ideas-to-take-to-the-plan)) plus a spool for
   events raised while no daemon or UI is listening. Remote and container
   hooks post to that environment's own `scryned`, so they never need to
   reach the UI machine.
9. **Tunnels and ports, from Orca:** a scan of listening ports (`/proc/net/tcp`
   with inode-to-PID mapping) in each daemon, dev-server URLs taken from
   terminal output, and saved forwards restored with the reconnect backoff.
   A forward or a tunnel terminal that stops feeds attention, which Orca does
   not do. This covers the design's open question about keeping a tunnel
   quiet in the Inbox and remote dev-server URLs in previews.
10. **Do not adopt:** Orca's WebSocket server with its own encryption (SSH
    and Unix socket permissions are enough here), its multi-client and mobile
    runtime, and Zed's client-side remote terminals.

Additions from the 2026-11-10 reading, detailed in [VSCodium, REH and
Paseo](#vscodium-its-remote-extension-host-and-paseo-2026-11-10):

- A terminal holder process separate from the rest of `scryned` (from Paseo),
  with a frozen envelope and a drain rule for upgrades.
- Acknowledge and resend for protocol messages (from REH), with a queue cap.
- A lifetime count in which every live terminal holds the daemon open.

### Emulator for the daemon

The daemon's terminal model need not be the UI's. The UI can keep
`alacritty_terminal` for rendering and parse the escape-sequence snapshot the
daemon sends; only `scryned` needs an emulator that can serialize its state.
Candidates, from crates.io and each crate's source on 2026-11-09 (APIs read,
nothing built or run):

| Crate | Licence and status | Snapshot support | Weak spot |
| --- | --- | --- | --- |
| [`libghostty-vt`](https://crates.io/crates/libghostty-vt) (Rust bindings to Ghostty's VT library) | MIT/Apache-2.0; 0.2.2 (2026-09); library pre-1.0 | A `Formatter` emits the screen as VT sequences, with options for modes, palette, cursor, SGR, hyperlinks, scrolling region, charsets, cwd (OSC 7) and kitty keyboard state. Its point types include scrollback ("full screen including scrollback", "history"), so a selection over history probably formats scrollback; unverified | Builds Ghostty from source with Zig by default (or `pkg-config`/prebuilt). Handles are `!Send`, so one thread per session |
| [`vt100`](https://crates.io/crates/vt100) | MIT; 0.18.1 (2026-10); widely used | `state_formatted()` restores the visible screen plus input modes (mouse, bracketed paste, alternate screen). `state_diff(prev)` emits the sequences that turn one state into another, useful for incremental updates | Scrollback is retained, but formatted output covers only the visible screen. shpool uses a fork and is replacing it ([shpool#46](https://github.com/shell-pool/shpool/issues/46)) |
| [`avt`](https://crates.io/crates/avt) (asciinema) | Apache-2.0; 0.20.0 (2026-11-04) | `dump()` restores visible buffers, cursor, modes and unfinished parser state | Documented as omitting scrollback; not a full-state snapshot |
| [`shpool-vterm`](https://crates.io/crates/shpool-vterm) | MIT (code from vt100) plus Apache-2.0; 0.2.8 (2026-10) | Built for session restore: emit a reset, then rebuild the whole terminal from memory | Young and small |
| Keep `alacritty_terminal` 0.26 and write a serializer | Already used by the app | Walk the grid, modes and cursor; Orca's `terminal-frame-restore-sequences.ts` (MIT) lists what must be restored | A few hundred lines Scryne owns and tests |

WezTerm's emulator core (`wezterm-term`) is not on crates.io (only a
third-party fork), and `termwiz` alone is not a full emulator.

Precedent: [herdr](https://github.com/herdrdev/herdr), a Rust multiplexer whose
sessions outlive the client, vendors `libghostty-vt` with its own patches;
[shpool](https://github.com/shell-pool/shpool) restores sessions with its
`vt100` fork and is moving to `shpool-vterm`.

Proposal, not a decision: try `libghostty-vt` first, since it is the most
complete emulator and its formatter already serializes, the closest match to
Orca's headless xterm. Keep `vt100` as the pure-Rust fallback if the Zig build
is unwelcome. Either way, scrollback is the weak spot; if a formatter cannot
emit it, send history rows as formatted lines before the screen snapshot.

Choose by test, not by reading. Record raw PTY output from a real Claude Code
session, including its full-screen UI. Feed it to each candidate, take the
snapshot, and replay that into a fresh `alacritty_terminal` as the UI would.
Compare the grid, cursor and modes with the raw output fed straight into
`alacritty_terminal`, and check scrollback separately.

## VSCodium, its Remote Extension Host and Paseo (2026-11-10)

Prompted by the owner's question of whether VSCodium and its Remote Extension
Host (REH, the `vscode-server` that remote windows connect to) belong beside
Zed and Orca as references for `scryned` and for a possible Electron UI. The
owner also suggested [Paseo](https://github.com/getpaseo/paseo), found while
looking for VSCodium-based ADE work. Sources were read on 2026-11-10, not built
or run:

- VS Code at commit `2bc64758` (main, 2026-11-10).
- VSCodium at `ca7f7b4`. It builds VS Code 1.143.1 (`e6468682`), so features
  that landed later on VS Code's main branch may not be in VSCodium yet.
- [Open Remote - SSH](https://github.com/jeanp413/open-remote-ssh) at
  `1e88324` (v0.5.1), the open-source SSH extension VSCodium recommends.
- Paseo at `f684804`.

Paths are relative to each repository.

### The UI goal

Owner, 2026-11-10, asking for a "no-compromise UI":

- Every file the owner meets opens with whichever of edit, view, diff and
  WYSIWYG editors suit it. That covers code, Markdown, HTML, images, audio,
  video, PDF and more.
- A full browser for viewing files and pages.
- Anything can sit in the left, middle, right or bottom area, tabbed or split.
- Good code editing, terminals, agents and Git.

This sharpens the [layout requirement](requirements.md#flexible-layout-and-navigation)
that any panel type can occupy any group. It also extends spec 009's previews
from one right-dock browser to viewers that can sit anywhere.

### The Remote Extension Host

VS Code's remote server runs the extension host, file system, search, terminals
and port tunnels on the remote machine. The workbench and rendering stay on the
client.

| Topic | What VS Code and VSCodium do | Source |
| --- | --- | --- |
| Process and transport | `server-main.ts` listens on `--socket-path` or a TCP port, behind a connection token. The client connects by WebSocket. Management, extension host and tunnel connections share one handshake that carries the client's commit | `src/server-main.ts`, `src/vs/server/node/remoteExtensionHostAgentServer.ts`, `serverServices.ts` |
| Framing | `PersistentProtocol`: a 13-byte header `[type u8][id u32][ack u32][len u32]`. Unacknowledged messages are resent on reconnect, and a gap in IDs triggers a replay request. It also has keepalive, pause and resume. The resend queue has no size cap | `src/vs/base/parts/ipc/common/ipc.net.ts` |
| Reconnect | The client retries after 0, 5, 5, 10, 10, 10, 10, 10 and 30 s, then keeps retrying until the grace time ends. The grace time is 3 h (`--reconnection-grace-time`). When a new client connects, every disconnected one drops to a 5-minute grace. After the grace time, the extension host is killed | `ipc.net.ts:304-308`, `src/vs/platform/remote/common/remoteAgentConnection.ts`, `extensionHostConnection.ts` |
| Server lifetime | Self-exit is off by default. With `--enable-remote-auto-shutdown`, the server exits 5 minutes after its last extension host or agent host goes away. **Terminals do not count.** Open Remote - SSH sets that flag and starts the server with a plain `&`, without `setsid`, `nohup` or a systemd scope | `src/vs/server/node/serverLifetimeService.ts`, open-remote-ssh `src/scripts/server-setup.sh:255` |
| Terminals | A ptyHost child process holds the PTYs. A detached remote terminal is killed when the grace time ends; local Electron terminals get 60 s. On reattach, a headless xterm with SerializeAddon replays **100 lines** by default (`persistentSessionScrollback`). "Revive" after a restart is a new shell with the old text painted in, not the same process | `src/vs/platform/terminal/node/ptyService.ts`, `terminal.ts:888-925`, `terminalPlatformConfiguration.ts:401-405` |
| Flow control | The PTY pauses when more than 100,000 characters are unacknowledged and resumes below 5,000. Only a client sends acknowledgments, so an unwatched agent that writes a lot of output stalls until someone attaches. That is inferred from the code paths, not observed | `src/vs/platform/terminal/node/terminalProcess.ts:333-339,610-626` |
| Several clients | No ownership rules: the last resize wins. A second window usually cannot attach a live terminal, because the process list returns only orphans | `ptyService.ts` |
| Versions | The server refuses a client with a different commit. Servers sit side by side under `~/.vscodium-server/bin/<commit>/`, with pid, token and log files beside them. Open Remote downloads VSCodium's `vscodium-reh-<os>-<arch>` tarball, which bundles Node, from GitHub releases | `remoteExtensionHostAgentServer.ts:351-357`, open-remote-ssh `src/serverSetup.ts:118`, vscodium `build/linux/package_reh.sh` |
| Ports | The remote extension host scans `/proc/net/tcp` and maps sockets to processes, the same way Orca does. It can also scan terminal output for localhost URLs. Forwards travel as tunnel connections over the same server connection | `src/vs/workbench/api/node/extHostTunnelService.ts`, `contrib/remote/browser/urlFinder.ts` |
| Containers | VSCodium's documentation lists Microsoft's Remote - SSH, Containers and WSL extensions as limited to Microsoft builds by their license, and names only Open Remote - SSH and WSL as alternatives. There is no open-source container attach | vscodium `docs/extensions-compatibility.md` |

**REH does not meet Scryne's main need.** Terminals end when the grace time
expires, when auto-shutdown fires or when the server exits. The process that
starts the server does not detach it from the SSH session. An unwatched agent
stalls after about 100 KB of output. VS Code is designed so a window recovers
from a dropped connection, not so a terminal outlives the window indefinitely.
`scryned` is needed whatever UI is chosen.

What `scryned` can take from REH:

- **Acknowledge and resend protocol messages.** Sequence IDs with a cumulative
  acknowledgment, resending on reconnect and a replay request on a gap. This
  covers control messages lost in a short network drop. Add the queue cap that
  VS Code lacks, and still never resend terminal **input** whose delivery is
  uncertain (candidate item 7).
- **A lifetime count for idle exit.** Each consumer takes a disposable token
  from the lifetime service. In `scryned`, every live terminal and agent would
  hold one, which is exactly what VS Code omits.
- **The install layout** under a per-user directory, keyed by version, with pid,
  token (mode 0600) and log files. This confirms candidate item 1.

### Paseo

Paseo is an Apache-2.0 ADE. A Node daemon owns agents and terminals. The
clients are a React Native (Expo) app that also serves as the web UI and runs
inside an Electron desktop wrapper, plus a CLI.

| Topic | What Paseo does | Source |
| --- | --- | --- |
| Agents | Driven through provider SDKs and servers (the Claude Agent SDK, Codex's app server, ACP) into Paseo's own timeline UI, not run as CLIs in terminals. Orchestration, schedules and agent-to-agent tools are built in | `docs/architecture.md` |
| Terminal worker | PTYs live in a **separate worker process**, not in the daemon. A launcher spawns it detached and exits, so the worker leaves the daemon's process tree. Losing the daemon means "no controller", not exit. Daemon restarts, crashes and upgrades keep terminals running. Rebooting the machine ends them | `docs/terminal-worker.md`, `packages/server/src/terminal/terminal-worker-process.ts` |
| Worker upgrades | Only an envelope stays fixed across versions: a 4-byte length prefix with `v8.serialize` frames, plus hello, list and shutdown messages. A new daemon adopts a worker at its own protocol version. It drains a worker one version older (the worker keeps its terminals and takes no new ones), and closes workers two or more versions older. At most two workers run | `docs/terminal-worker.md` |
| Runs from its own copy | Before launch, the daemon copies the worker bundle, shell integration and `node-pty` into `$PASEO_HOME/terminal-worker/<version>-<hash>/`. A package update therefore cannot remove files a running worker needs | `docs/terminal-worker.md` |
| Replay | A headless xterm keeps 10,000 history rows. Replay uses SerializeAddon plus state the addon misses: cursor style and visibility, SGR mouse encoding, and kitty and other input modes. It is sent in 64 KiB chunks and deduplicated against live output by revision | `docs/terminal-worker.md` |
| Backpressure | Each viewer holds at most 4 MiB during capture. If the worker socket backs up past 4 MiB, the stalled controller is disconnected; it reconnects and replays | `docs/terminal-worker.md` |
| Remote | Desktop and CLI tunnel to a daemon that is already running at `127.0.0.1:6767` on the host, through the user's OpenSSH. Paseo does not install or start it. Mobile clients use an end-to-end encrypted relay or Tailscale. A Docker image runs the daemon with a published port and a password | `public-docs/connectivity.md`, `docs/docker.md` |
| Browser | The desktop app enables Electron's `<webview>` tag, as Orca does. Agent browser tools are opt-in | `packages/desktop/src/main.ts:709`, `public-docs/browser.md` |

What `scryned` can take from Paseo:

- **Split the terminal holder from the daemon.** A small process owns PTYs and
  emulators and is detached from the daemon's process tree. The rest of
  `scryned` (files, Git, watches, client connections) can then restart or
  upgrade freely. With this, upgrades only need the drain rule for the holder,
  which improves on candidate item 3: Orca keeps whole old daemons running. It
  also lets the holder be written in a different language from the daemon if
  the emulator test (candidate item 4) favors xterm.
- **A frozen envelope plus a drain rule** for the holder's protocol, and
  launching the holder from its own versioned copy.
- **Paseo's list of modes SerializeAddon misses**, as a checklist for the
  emulator test whichever crate is chosen.

Not adopted: SDK-driven agents in Paseo's own timeline (Scryne keeps agent CLIs
in terminals with their own authentication and policy), orchestration and
schedules (Scryne is not a harness), and the mobile relay. A password-protected
TCP port is also out, since SSH and Unix socket permissions already cover access.

### The VS Code workbench as a UI

| Requirement | VSCodium/code-oss | Source | Extension or fork |
| --- | --- | --- | --- |
| Free arrangement | Editors live only in editor groups: a grid, floating windows and modal windows. Views (Explorer, source control, chat, the panel terminal) live only in the primary sidebar, the panel or the secondary sidebar. Views can move between those areas, and the panel can sit left, right, top or bottom. An editor cannot go in a sidebar, a general view cannot become an editor tab, and one group cannot mix the two. An internal `ViewEditorPane` exists, but only the Agents window uses it | `src/vs/workbench/common/views.ts`, `browser/parts/editor/viewEditorRegistry.ts`, `auxiliaryEditorPart.ts` | **Fork** to remove the split |
| Terminals | A terminal can be a panel view or an editor, and can move into a new window | `src/vs/platform/terminal/common/terminal.ts:736` | Built in |
| Editors per file type | Custom editors with `default` or `option` priority ("Reopen Editor With…"), and user overrides through `workbench.editorAssociations` | `contrib/customEditor/common/extensionPoint.ts` | Extension |
| Diff for custom editors | By default a diff shows two custom editors side by side. Inline and coordinated diffs need the **proposed** `customEditorDiffs` API | `src/vscode-dts/vscode.proposed.customEditorDiffs.d.ts` | Extension, with proposed API enabled |
| Media | Built into the core now. Images are previewed natively; mp4/webm video and mp3/wav/ogg audio play in a webview. Each has a side-by-side diff | `contrib/mediaPreview/` | Built in |
| PDF and WYSIWYG Markdown | Neither is built in. Markdown has a read-only preview | — | Extension (pdf.js, a rich editor as a custom text editor) |
| Webviews | Sandboxed iframes. Each is created once and absolutely positioned over a placeholder (`overlayWebview.ts`), so moving it between groups does not reload it: the same pattern Orca uses. Resources come only from declared roots, and range requests are supported | `contrib/webview/browser/overlayWebview.ts`, `resourceLoading.ts` | Extension |
| Browser | A new native browser editor built on Electron `WebContentsView`. It paints a screenshot while hidden and **pauses** when menus, quick input or notifications overlap it, which is the same layering problem GPUI has. It includes DevTools Protocol, emulation and agent tools. It can only sit in the editor area | `src/vs/platform/browserView/electron-main/browserView.ts`, `contrib/browserView/electron-browser/webContentsViewHost.ts`, `overlayManager.ts` | Fork to move it |
| Git | The built-in extension scans for repositories with settings such as `git.repositoryScanMaxDepth` and `git.autoRepositoryDetection`. It works only on `file:` URIs (or through REH), so it cannot see files served over a custom `scryned` scheme | `extensions/git/src/model.ts:548,1126` | Extension |
| Agents | Chat, agent sessions and an agent host are built in. VSCodium removes the bundled Copilot parts | `contrib/chat/`, vscodium `patches/52-ext-copilot-remove-it.json` | Extension or provider |

The owner already found VS Code's [layout and navigation](requirements.md) the
main mismatch. That mismatch is the editor/view split, and it lives in the
workbench core, which ships monthly. A VSCodium extension could still be a
`scryned` client cheaply: VS Code's `Pseudoterminal` API can show terminals
the daemon holds, and a file system provider can serve its files. Language
servers and the Git extension would not follow files onto a custom scheme,
though, and the layout would stay as it is.

### What this means for the UI

| Route | Free arrangement | File types and browser | Cost |
| --- | --- | --- | --- |
| VSCodium with Scryne extensions, REH for editing | No: the editor/view split stays | Custom editors cover most types. PDF and WYSIWYG Markdown come from extensions. The browser is limited to the editor area | Low to start; still needs `scryned` for persistent terminals and containers |
| Fork of the VSCodium workbench | Possible | As above | Highest: invasive patches against a monthly upstream |
| Own Electron UI over `scryned` | Yes, by design. The [FlexLayout trial](../prototypes/flexlayout-trial/docs/results.md) moved a dirty Monaco document between layouts without remounting it | Web components: Monaco, xterm.js, pdf.js, Chromium media and a rich Markdown editor. Browser through `<webview>` (Orca, Paseo) or VS Code's placeholder-and-pause `WebContentsView` | Build the shell. Memory and idle CPU are higher, as measured in the [GPUI trial](../prototypes/gpui-trial/docs/results.md) |
| GPUI, as today | Yes for native panels | Every web, PDF or media view is a native overlay that cannot be clipped or covered; WYSIWYG must be built | Lowest resource use; most viewer work |

Proposal, not a decision: the no-compromise goal points to a web-technology
UI. Of those routes, an own Electron UI over `scryned` fits best, because
VSCodium cannot meet the layout goal without a deep fork. Reuse MIT parts of
code-oss where they help: Monaco, the overlay-webview pattern, the media
previews and terminal shell integration. Whichever UI is chosen, `scryned` comes
first, since REH cannot provide what it does. Step 1 of the [migration
order](#existing-seams-and-migration-order), one local terminal surviving
closing the UI, does not depend on the UI decision. A UI trial can then be
timeboxed against a real daemon: one Electron window attached to a `scryned`
terminal, with a browser, a PDF and a Markdown editor moved freely between
areas.

**Daemon language.** The owner is open on this too. Keep Rust for `scryned`:
one static binary per architecture can be copied into an SSH host or a
container. REH tarballs ship Node, Paseo needs npm plus native `node-pty`
builds, and Orca uploads a runtime. TypeScript's main advantage is
`@xterm/headless` with SerializeAddon, which VS Code, Orca and Paseo all use.
The terminal-holder split above keeps that open: if the emulator test favors
xterm, only the holder needs to run on Node.

## Reference research and licensing direction

These are official documentation/manifest observations checked November 8,
2026, not a code-level audit of either application's protocol.

| Reference | Observed behavior | What Scryne can learn |
| --- | --- | --- |
| [Zed remote development](https://zed.dev/docs/remote-development) | UI, highlighting and unsaved state are local; source, terminals and tools are remote over SSH; the server is installed during connection | Local interaction over remote operations, environment identity, server distribution; the page does not establish Scryne's requested indefinite detached lifetime |
| [Zed dev containers](https://zed.dev/docs/dev-containers) | Docker/Podman environments run project tools; devcontainer configuration can build/start an environment | Transport/environment boundary; attach to existing devbox before importing container management |
| [Orca session restore](https://www.onorca.dev/docs/model/session-restore) | A daemon owns PTYs; UI quit/crash can reconnect to live agents and output; host/daemon failure ends live processes | Explicit distinction between live reattach and persisted restoration |
| [Orca SSH worktrees](https://www.onorca.dev/docs/ssh) and [remote servers](https://www.onorca.dev/docs/remote-servers) | Remote-host and server workflows are documented | Reconnect, versioning, reattach and ports were read in code on 2026-11-09; see [Remote terminals in Orca and Zed](#remote-terminals-in-orca-and-zed-2026-11-09). Do not import its worktree-first product workflow |
| [VSCodium](https://github.com/VSCodium/vscodium) and its Remote Extension Host | Read in code on 2026-11-10. The remote server keeps a window recoverable through drops, but kills detached terminals after a grace time | Protocol acknowledgment and resend, a lifetime count, a versioned install layout; see [VSCodium, REH and Paseo](#vscodium-its-remote-extension-host-and-paseo-2026-11-10) |
| [Paseo](https://github.com/getpaseo/paseo) | Read in code on 2026-11-10. A Node daemon, with terminals in a separate worker that outlives daemon restarts and upgrades | A terminal holder separate from the daemon, and a drain rule for upgrading it |

MIT remains the working license target. The owner prioritizes a useful,
low-friction ADE and eventual sharing over commercial distribution, and is
open to reconsidering licensing if a concrete dependency warrants it. This is
not a decision to relicense Scryne now; [LICENSE](../LICENSE) remains unchanged.

Zed identifies its source as primarily GPL-3.0-or-later, with Apache-2.0
components where marked; its `remote` crate explicitly declares GPL-3.0-or-later.
Use behavior and documented architecture as reference for an independently
implemented Scryne design. Do not copy or translate that crate into the MIT
codebase as though it were Apache-licensed GPUI. Any deliberate code reuse needs
its actual license evaluated first. [Zed licensing](https://github.com/zed-industries/zed#licensing),
[remote manifest](https://github.com/zed-industries/zed/blob/main/crates/remote/Cargo.toml)

Orca's repository LICENSE is MIT and requires preserving its notice when code
is reused. Check the specific files and their dependencies as well; a repository
license does not erase third-party obligations. This document imports no source
code from either application. [Orca license](https://github.com/stablyai/orca/blob/main/LICENSE)

Code-oss (VS Code's source), VSCodium and Open Remote - SSH are MIT. Microsoft's
marketplace and its Remote - SSH, Containers and WSL extensions are licensed
only for Microsoft's own builds, so a VSCodium-based route uses Open VSX and
the open-source remote extensions (VSCodium `docs/extensions.md`). Paseo is
Apache-2.0, which is compatible with MIT but requires keeping its license and
NOTICE with any reused code. No code from these projects is imported.

## Upstream maintenance and narrow patches

The owner's maintenance direction is to check GPUI Kit updates regularly.
The [recurring TODO](../TODO.md#dependency-maintenance) uses a weekly cadence
and an additional check before dependency/viewer work, recording release notes,
compatibility and the upgrade/defer decision. Checks do not automatically change
dependency pins; candidate upgrades need regression and native-window checks.

Zed's GPUI, Longbridge's GPUI Kit/snapshot packaging, and the third-party
`gpui-video-player` have separate release schedules. Public GPUI work remains
active, including [GPU benchmark work](https://github.com/zed-industries/zed/pull/66396)
and [framework cleanup](https://github.com/zed-industries/zed/pull/66156).
GPUI Kit [0.9.0](https://github.com/longbridge/gpui-kit/releases/tag/v0.9.0)
was released November 2 with `gpui-pre` 0.3.11. This evidence does not support
an abandonment claim, nor does it promise third-party integration compatibility.

Scryne is on Kit 0.8.1 / GPUI snapshot 0.3.10; the video player currently pins
0.3.9. Prefer a compatible release or narrow, tested player patch over a broad
GPUI fork. If necessary the owner accepts browser-based media; browser engines
still need actual codec/container tests. Upgrading Kit alone does not resolve
an older player pin. A focused fork should track its upstream base, local patch,
tests and removal condition. Do not turn framework maintenance into Scryne's
primary project without a demonstrated blocker.
