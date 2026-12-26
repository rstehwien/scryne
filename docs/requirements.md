# Workflow and requirements

Current workflow requirements. The [desktop design](design.md) describes interaction;
the [daemon architecture](daemon-architecture.md) and [protocol](scryned-protocol.md)
define ownership and service contracts. [Handoff](handoff.md) distinguishes built
behavior from this target; [TODO](../TODO.md) tracks unfinished work.

## Why Scryne

The primary workflow is development through existing AI agents, with the human
writing and annotating specifications, reviewing plans and changes, steering
sessions, occasionally editing code, and checking builds or tests.

Managing attention across many repositories and terminals has become harder
than editing code. A normal day can involve:

- Several agents researching or implementing unrelated work.
- A specification whose changes span a DTO library, service, and client.
- Markdown artifacts that outlive any particular agent session.
- Git changes that must be reviewed and committed by the human.
- Host terminals running services, tests, or tunnels that may need attention.

Opening an entire source directory in an IDE makes cross-repository work
possible but can trigger unnecessary language-service work. The reference
workflow includes approximately 200 repositories at work. Git status checks are
useful; automatically importing Java projects or scanning dependencies is not.
Debugging and completion are low priorities. Most builds and tests use commands
such as `mvn clean test`.

## Core ideas

The [daemon architecture](daemon-architecture.md#workspace-model-and-clients)
defines the headless workspace boundary; [product fit](comparison.md) lists
evaluation criteria.

- **An ADE.** A near-IDE experience, focused on many projects and agents across
  several machines.
- **Every file, every mode.** Where appropriate: view, edit, Git diff
  and open with an external application. Not every binary needs a viewer; a
  Blender file opens in Blender.
- **UI and daemon are separate.** Work keeps running while the UI is closed or
  disconnected.
- **The UI fits how you work.** It is customizable, with sensible defaults.
- **Local, SSH and containers feel the same.** A phone client may come later.
- **Projects are loose collections.** A project holds zero or more folders,
  terminals and agents. Worktrees can be spun off so similar work proceeds at
  the same time.
- **Frictionless.** Open the app and start a project quickly; add other things
  as you go.
- **Light scanning.** Keep filesystem discovery and service work bounded, including
  when projects span hundreds of repositories.
- **Attention management.** Show what needs attention, with one inbox for
  everything.
- **Focus mode.** Switch to a project and see just what it needs, without
  hunting through every tab and panel.
- **All dev work in one place.** This eventually needs good Git tools and a
  browser.

Agents start as their own CLIs in terminals, so the terminal is essential.
Structured integration such as ACP may come later, alongside terminals rather
than replacing them.

## Work, artifacts, repositories, and sessions

Work may be research, design, implementation, or review. It need not have a
specification. A project is a named grouping of folders, files, repositories and sessions
within a daemon workspace. Each completed user-created project contains useful
work, including a session-only project. Client focus mode filters tabs, while
the Inbox remains global across projects.

A typical piece of implementation work may contain a spec, questions, a plan,
and several agent sessions. Sessions often happen in series: draft a spec,
critique it, create a plan, implement a phase, and review the result. One
session can also span several stages. Do not force a fixed pipeline or one session per spec.

Most work concerns one repository. Some work has a main repository holding the
spec and additional repositories with related changes. Sessions and repositories
therefore have many-to-many relationships. An agent's current directory alone
does not describe its entire scope.

Managing several projects and many repositories together is essential. Each
session belongs to a project; moving its cwd does not change that association.
Do not assume an agent's internal subagents are independently accessible terminals.
Application metadata can record relationships, but Markdown files remain durable
artifacts readable without Scryne.

## Markdown and occasional code editing

Markdown is a primary communication surface with agents. Comments are inserted
directly where they belong. For example:

> Decision: ...

That comment is an ordinary blockquote saved in the Markdown file, not a private
application annotation. A Markdown file is read and edited in one view, Edit:
formatted, with the line at the cursor as source. Adding a comment or answering a
question must not require switching to Source. Source mode remains readily available. Mermaid diagrams
should render; graphical editing of Mermaid is low priority. Editing their
fenced source in place is sufficient initially.

Code editing needs syntax highlighting and normal editor operations, without
requiring language servers. Scratch documents should survive application closure.
Mouse selection, copy/paste, and keyboard navigation all matter. Test ordinary
short pastes as well as large/multiline input.

## One file, multiple view modes

Use one open panel per file by default. Editing and diffing
are modes of that panel, not reasons to open duplicate tabs.

- Code documents open in Following file state with Source and Diff presentations available; local editing enters Editing draft.
- Markdown documents have Edit, Source, and Diff modes, and open in Edit.
- Diff presentation can be inline or side by side, with an explicit comparison
  target such as unstaged, staged, or branch changes.
- Opening from the tree, a Git change entry, search, a terminal link, or an agent
  reference finds the existing document panel first.
- A request to inspect a diff focuses that panel and selects the relevant diff.
- Reveal a collapsed area and bring an obscured tab into view when navigating.
- A second view is an explicit action. It should share the document rather than
  silently create a divergent unsaved buffer.

Exact behavior when a normal file-open request finds a panel already displaying
a diff remains a design detail. Preserve edits and undo history across modes.
Keep the working document, disk version, Git index, and comparison base distinct.

## Flexible layout and navigation

Use the agreed [terminology](glossary.md): panels belong to tabbed groups. Named
areas are an application-level concept for arranging and hiding related groups.

Ordinary panels can occupy any group; the native Browser Preview has a
dedicated right-dock surface. A terminal has the same placement freedom
as a document, Git review list, or attention inbox. Preferred destinations from
configuration are defaults, not permanent placement restrictions.

Multiple panels in a group appear as tabs. Splitting an area creates several
groups so multiple terminals or documents can be visible together. Desired area
behaviors include collapsing to reclaim space, restoring the previous layout,
and potentially a temporary slide-out reveal. Configuration files should be
able to describe named areas and default panel destinations. A graphical settings
editor is not required initially.

Defaults come first and choices come later. Each panel type
has a default area, so nothing has to be chosen before work starts:

| Panel type | Default area |
| --- | --- |
| Projects, Inbox | Left |
| Agents, files | Middle |
| Terminals | Bottom |
| Browser | Right |

Dragging a panel elsewhere is always allowed, and the default area can be
changed in configuration. Asking a new user to place everything would break
the frictionless start.

Splitting is not limited to the edges. A tab can hold its own split layout, for
example a grid of the terminals running port forwards. Day to day, the
arrangement will likely stay close to VS Code's. The flexibility is for
arranging things differently when a task calls for it.

Too many tabs must not make work disappear. Proposed navigation includes:

- A searchable picker of all open panels, with repository/project and area.
- An accessible overflow list for each group.
- Recent-panel switching and next-item-needing-attention navigation.
- Attention counts on collapsed areas and groups containing hidden tabs.
- Path/repository labels when basenames collide.

Avoid unsolicited focus changes and automatic tab reordering when notifications
arrive. Panel placement and process/document lifetime must be separate: moving
or hiding a terminal must not restart its agent.

## Attention as a shared capability

The application needs to distinguish ongoing state from unread events. Reading
an alert is not the same as resolving the condition that caused it.

| Source | Examples of attention |
| --- | --- |
| Agent session | Input needed, permission requested, turn finished, failure |
| Terminal/process | Password or MFA prompt, command exit, lost connection |
| Repository | New uncommitted changes, new commits not yet reviewed |
| Document | Unsaved edits, changed on disk, changes since last inspection |
| Service/tunnel | Process stopped, authentication needed, health check failed |

An agent finishing a turn is not proof that a spec is complete or tests passed.
Likewise, a silent terminal is not proof of completion. A filesystem change is
external until an integration supplies evidence of who caused it; do not label
every external edit as an AI edit.

Where status comes from, in what order, and the session states are set in
[design](design.md#attention). Keep background-work indicators separate
where available. Notifications should reveal the relevant panel on demand, even
if it is hidden, without stealing focus merely because an event arrived.

## Git review across repositories

Maintain a repository overview that emphasizes changes needing review instead
of presenting all repositories equally. Changes can belong to work that
spans several repositories, while Git operations remain per repository.

Needed operations include file/hunk selection, staging, unstaging, inline or
side-by-side diffs, and commits. Branch comparisons are needed for reviewing
other people's work and agent-created commits. A clean working tree is not
equivalent to having nothing to review.

At work the human must review and commit, then create a pull request. At home
agents may commit on branches. Scryne should accommodate both workflows without
imposing the work policy everywhere. An optional suggested commit message should
land in an editable draft, with the human retaining control of the commit action.

Agent autonomy and isolation are separate. Profiles may run tools allowed to
commit on branches; developer policy controls merging, pushing and opening PRs.
Containers protect host credentials; worktrees separate checkouts. Neither implies
authority for a tool to cross the developer's delivery gates.

Track review against the content inspected: later changes should become pending
again. Do not clear review state merely because a repository panel received focus.
Define how staged changes and concurrent agent edits affect that state before
implementing it.

## Host and sandbox coexistence

Linux, macOS and native Windows have equal standing for daemon and desktop
architecture. WSL is another Linux environment. Each host/container daemon owns
its paths, launch behavior and authoritative files; clients use the same contracts
through local, SSH, private WSS/Tailscale and Docker/Podman routes. A workspace's
identity is independent of its route, process incarnation and UI layout.

Existing work-specific security controls and curated command tools remain
external. Scryne should respect a configured launcher and environment rather
than recreate that security system or silently fall back to host execution.
Those work-specific controls are not required at home.

A host client can present host projects and container projects together. Path
spelling need not match between environments; resolve operations on the owning
daemon. A failed sandbox launch never falls back to host execution. Existing
container administration and agent autonomy flags remain the user's configuration.

Session identifiers should route events independently of repository paths.

Tunnels must run on the host in the reference workflow. Process health, a
listening port, and actual connectivity are different signals. The app should
surface authentication prompts without recording passwords.

## Scope boundaries

The initial focus is agent monitoring, Markdown/code editing, Git review and
commits, flexible layouts, and terminal attention. Scryne is not a new agent
harness and should not require its own model service or paid inference offering.
Subscription-based agent CLIs are first-class; local and API-backed harnesses
are welcome too.

Built-in Jira, GitHub PR comment management and browser automation are not
initial requirements. Existing command tools and web interfaces can continue
doing that work. The desktop Browser Preview displays HTML, web pages and media in a dedicated
right-dock panel; it does not imply automation. Optional integrations may later produce Markdown
artifacts or attention events.

Optional task tracking can use existing Markdown plans and external systems.
It must not make a task board or prescribed agent workflow mandatory.

## Persistent services and editing recovery

UI closure and disconnection leave daemon processes running. Empty daemons run
until explicitly stopped; services are opt-in and sign-out survival requires a
platform-tested deployment. Reboot/container shutdown loses live processes.
Reattachment, process restart and agent-conversation resume are distinct.

Several clients can connect simultaneously. Deliberate input or resizing acquires free
terminal control; occupied takeover is explicit. Passive attach/reconnect
never steals it, ownership expires five seconds after the last accepted input or deliberate resize, and uncertain
input is never replayed. Exited status/attention persists independently of bounded
final output retention.

Authoritative files stay in the daemon environment. Client buffers/base versions
and undo are local; drafts stay on their originating device. Hash-first reconnect
uses exact-byte SHA-256, then identity/revision checks. External edits offer an
explicit undoable three-way merge; reads/saves expose limits against direct writers.

Files open in Following file; local changes enter Editing draft. Confirmed explicit Save
returns the current draft to Following file, with newer edits retained. Undo and matching
external bytes retain Editing draft/recovery until Save or explicit close/discard.
Manual edit closure offers Save/Discard/Cancel and cannot close on failed/uncertain
Save. UI shutdown/crash preserves recovery instead of saving or discarding files.
Checkpoint drafts/bases at least every two seconds under continuous typing;
show recovery failures and never silently evict drafts. Browser clients disclose
unavailable durability and offer export.

Deletion keeps saved bytes or draft content available for Close or Save and restore.
Restoration is create-if-absent; competing replacement cannot be overwritten.
Unresolved deletion recovery survives shutdown, and incomplete bytes disable restore.

Previews and embedded assets have finite TTLs/quotas separate from recovery.
Last-view closure/navigation/shutdown starts idle expiry; crash accounting cannot
pin remembered tabs while absent. Reopen/back/forward validates hashes, reuses
retained equal bytes and fetches missing/changed bytes. Offline content is visibly
unvalidated or unavailable. Late refresh results never replace edits.

Markdown links/assets resolve relative to workspace source location. Render HTML
and Mermaid within the protocol's isolated, bounded client rendering contract;
invalid/oversized diagrams keep editable source and visible fallback. Active
content has no daemon credentials or command authority.

Deliberate terminal resizing, like input, acquires free control and renews its
five-second lease without taking an occupied lease. One session has one view per
client instance. Passive clients display server dimensions with upper-left
alignment, background padding and scrolling, and never resize in response.

The TUI inherits shared client resource limits and content-isolation policy.
Renderer coverage is selected after library evaluation, with explicit fallbacks
for unsupported or oversized content. Edit should make images and
Mermaid diagrams visually understandable; source-only fallback is not the visual
goal. Broad Mermaid syntax coverage is a target rather than an MVP guarantee.
In Edit the line at the cursor is source and the rest stays formatted; adding,
moving and removing table rows and columns is done in Source.
