# Scryne desktop design

This document describes client interaction and product requirements. The
[daemon architecture](daemon-architecture.md) assigns authority and the
[protocol](scryned-protocol.md) defines service semantics; [client editing](client-editing.md)
holds the editor, recovery and preview policy clients share. [Handoff](handoff.md)
records current runtime coverage; [TODO](../TODO.md) tracks unfinished features.
This is not a phased implementation plan.

## Workspaces and projects

A workspace belongs to one per-user daemon. A client window can present several
workspaces and several clients can present the same workspace. Workspace IDs,
not hostnames or route strings, disambiguate projects, sessions and files.
Disconnected work remains visible as stale; it is not treated as deleted.

Projects group folders, files, repositories and sessions. A completed New project
action needs at least one folder, file or session; a session-only project is
useful for tunnels. New session shows its selected project and allows changing
it. With no project, starting useful work creates one. Each session belongs to
its project even when its cwd changes. Folders can belong to several projects
and overlap; daemon listings/watches/Git state are shared behind those views.

Closing/removing a folder changes membership, never disk contents. Close project
handles edited files through Save/Discard/Cancel, preserving shared views and
cancelling closure on failed/uncertain saves. Running sessions remain discoverable
under a dimmed closed project until ended or moved. A project cannot disappear
with hidden running work. Open recent restores presentation, not dead processes.

Folder enumeration is lazy and virtualized. Tree filtering searches loaded rows;
full project search is a separate cancellable daemon service. Preserve selection,
focus and expansion on external changes. Do not start language/dependency indexing
merely because a project contains hundreds of repositories.

## Attention

The daemon owns process status and shared attention/acknowledgments. The client
owns display and its local document notices. Viewing marks an observation read;
it does not resolve a blocked condition. Acknowledgment carries the observed
revision so newer attention is not lost to a stale click.

| Condition | Presentation and clearing |
| --- | --- |
| Unknown or idle | Session remains in Projects; no Inbox row merely for being alive |
| Working | Working indicator on session/tab; no attention row merely for ongoing work |
| Needs permission, input or authentication | Amber attention; persists until evidence changes the condition |
| Done | Green completion; stays until deliberate input, resumed work or dismissal; read and unread remain distinguishable |
| Error or abnormal exit | Error attention; exit metadata remains until acknowledged/removed |
| Normal unseen exit | Completion observation; retained final screen may expire independently |
| Changed or deleted file | Client reconciliation notice; never overwrite a draft or infer deletion from connection failure |
| Repository conflict or reviewable changes | Repository attention; viewing is not approval or a Git write |

Only sessions managed by the daemon are monitored. An agent typed into a plain
shell is recognized by its reports until it returns to the shell. Process and
conversation IDs remain distinct. In-band OSC status, shell command boundaries,
explicit integrations and labeled watch patterns provide evidence; silence or
an agent saying Done does not establish that a plan is complete.

Status records expose their source. In-band reports are forgeable display data;
they never authorize terminal input or commands. Control characters and payloads
are bounded. Hook installation shows a settings diff and requires explicit action;
removal restores the user's configuration. Integration failure must not stop an
otherwise usable agent. Credentials and sandbox policy remain external to the
agent monitor.

Plain-shell output alone does not add Inbox rows. Program exits and configured
watch rules can do so. `monitor` profiles surface unfocused command completion;
watch-rule `until` clears prompts answered outside the terminal, such as browser
authentication. Process health, a listening port and actual connectivity are
separate signals. Never record passwords.

The Inbox groups attention by workspace/project. Working/idle sessions remain
in Projects. Empty project headers disappear from the Inbox, while collapsed
headers retain attention counts. The Inbox sits above Projects, hides when empty, sizes to its
rows and minimizes nonempty content to a strip. Resolving attention from any view updates all
views. Focus mode filters tabs, not the global Inbox; choosing an Inbox row
reveals its project and resource without losing another project's drafts.
Notifications never reorder tabs or steal focus on arrival.

## Launching and controlling sessions

Profiles are configurable user data, ordered for display, with shell/program or
command, cwd, environment, icon, label, target environment and optional agent
resume templates. Commands meant to return to a prompt run in the user's shell;
a program profile may replace it. Launcher configuration is interpreted in the
daemon environment, including shell quoting and environment setup. A failed
sandbox launch is visible and never retries outside the sandbox.

Every session has an icon and label. A user rename is pinned until cleared;
otherwise use reported title/profile/command information. Tooltips add workspace,
project and cwd to disambiguate equal names. A session's current directory can
move outside its project's folders without moving the session to another project.
A container's cwd is not translated by assuming the same client path exists.

Attach is passive. Deliberate input acquires a free terminal atomically; occupied
control requires Take control. Resize is holder-only and never extends ownership.
The five-second input lease, generation checks, queue bounds and checkpoint-ready
condition are shared client policy. Disconnection disables input; no uncertain
keystrokes are replayed. A stale display is labeled until a complete checkpoint
and contiguous output can replace it atomically.

Hiding a tab does not end its process. End session explicitly terminates it;
Stop daemon identifies affected work and checks fresh state before ending it.
UI exit preserves sessions and local edited recovery. Reconnect attaches existing
processes. Process restart creates a new session; conversation resume invokes the
agent's configured interface and never claims process continuity. A missing
conversation ID needs an explicit picker/restart decision rather than blindly
resuming the latest conversation in several tabs.

Worktree creation is an explicit supported workflow, with user-selected name,
branch and target directory, optional setup command and visible failures. Removal
must refuse dirty work unless separately authorized; it never follows implicitly
from hiding a session. Defaults, multi-repository creation and autonomy gates are
backlog decisions. Isolation of credentials requires a container or other target
environment; a Git worktree alone does not supply it.

## Git review

Git runs in the owning daemon environment through the Git CLI. Review includes
uncommitted and untracked changes and unpushed commits. Gitignored files do not
enter Git review counts; an open ignored file still receives file-change notices.
A clean checkout may contain unreviewed commits. Repositories without a remote
must not show every commit as permanently awaiting push.

Discovery walks chosen project roots with bounded depth/work, skips heavy build
and dependency directories, and stops at a valid `.git` directory/file. Additional
repositories can be found through explicit files, session cwd and worktree lists.
Collapsed repositories still show branch, operation and change counts. Listings
and status have separate lifetimes; expanding a tree is not required for status.

Read-only status uses porcelain v2 and bounded concurrency/timeouts. Avoid optional
locks and automatic fsmonitor/index mutation. Repository metadata polling and
bounded periodic sweeps catch external work, with targeted invalidation on known
file/Git changes. A slow repository is visible and does not block the UI or other
repositories. Exact backend budgets belong to each service's implementation spec.

Repository rows emphasize work needing review, with expandable changes and
commit ranges. File entries show both paths for renames. A deleted file remains
viewable through a diff. Open/focus the existing file panel in the requested
comparison mode: HEAD, staged, unstaged or a named range. Diff in context includes
expandable unchanged runs, Whole file and side-by-side views. Viewing a diff never
silently alters the working draft.

Stage/unstage/revert and commit use explicit actions. Discard asks first; commits
run normal Git hooks and show command/output. Writes respect repository activity
and locks, but external writers can race: surface conflict/partial/unknown outcomes
through the daemon operation contract. Viewed marks bind inspected content; later
changes become pending again. Commit/merge/push/PR policy remains with the developer.

## Layout and navigation

| Panel kind | Default area |
| --- | --- |
| Projects and Inbox | Left, Inbox above Projects |
| Agent sessions and files | Main |
| Ordinary terminals and utility sessions | Bottom |
| Browser Preview | Right, dedicated native-webview surface |

Ordinary panels can move among groups, split right/down and keep tabs visible
when alone. Collapse/reveal restores the layout; navigation reveals hidden
panels. The Projects toggle follows the panel's location. Crowded tabs need
overflow, a searchable panel picker, recent switching, next-attention navigation
and labels for equal basenames. File-driven defaults remain configurable.

A Temporary document tab is replaceable; a Kept tab stays open until explicitly
closed. Double-click, Keep open, editing, moving, splitting or creating an
additional view keeps the tab open. The TUI allows one Temporary document tab
per project per group; agents, terminals and scratches are never replacement
targets. Saving does not make a Kept tab Temporary. Tab lifetime is independent
of Following file/Editing draft state and Source/Preview/Diff presentation.
Shared views retain one document and undo history; closing one view cannot
discard content still used by another. See [TUI design](tui-design.md) for its
named layouts, routing, Focus mode and command discovery. Desktop-specific
native-webview constraints below do not apply to the TUI.

The native Browser Preview is a dedicated right-dock exception to free tab/split
placement. It starts its engine on demand, hides under interfering overlays and
pauses hidden media. Broader browser tab/layout behavior is separate work.

## Files, Markdown and previews

A file is identified by its workspace location, never its cache path or inode. One panel
per file is reused by default; explicit extra views share buffers. Source,
Preview and Diff are presentations of that document; a Markdown file has Edit,
formatted with the cursor's line as source, in place of Preview. Opening starts in Following file;
local changes enter Editing draft and protect draft/base recovery. Undo to identical
bytes does not leave Editing draft. An explicit confirmed Save returns the current
generation to Following file; failed/unknown saves and newer edits stay protected.

Manual edit closure offers Save/Discard/Cancel even after undo. Save and close
waits for confirmation; Cancel stays open. Discard releases that draft and never
puts its bytes into saved preview caches. UI shutdown/crash instead preserves
Editing draft records, pending saves and deletion-restoration content on the originating
client. Drafts and bases checkpoint at least every two seconds, including continuous
typing. Failures are visible; browser clients disclose unavailable durability and
offer export. There is no implicit authoritative autosave or draft handoff.

Reconnect compares exact-byte SHA-256 with the saved base before download/diff.
Equal retained bytes avoid transfer but never substitute for revision checks.
An agent rewriting an open file refreshes a Following file document automatically;
Editing draft documents retain local text and get an
explicit base/local/remote merge preview. Apply merge is undoable; overlaps need
resolution and Save remains explicit. Late fetch/render results cannot replace a
newer edit or navigation. Deletion keeps available bytes open, protects restoration
content and offers Close or Save and restore. Create-if-absent cannot overwrite a
competing recreation. Missing complete bytes disables restore with an explanation.

Markdown comments are ordinary blockquotes labelled Decision, Question, Note or
Reply, or not at all. Comment/Reply in Edit inserts the quote below the cursor's
block, or in the comment, as one undoable range edit and leaves the cursor in
it; Enter goes on with the `> `. Checkboxes likewise edit source ranges. Untouched bytes, encoding
and line endings are preserved. No separate annotation store is required. The
[TUI design](tui-design.md#editing-markdown-in-edit) says how `scry tui` does this.

Links and embedded assets resolve from the source's workspace location. Navigation
keeps locations/fragments/scroll history independently of cached bytes. Last-view
closure or navigation starts a 30-minute idle TTL; an open reference suspends it
but not quotas. Shutdown/crash accounting cannot pin remembered tabs indefinitely.
Reopening/back/forward checks identity/hash before reuse; offline retained bytes
are labeled unvalidated and missing/expired content is explicitly unavailable.
Disposable caches never evict edited bases or deletion recovery.

The protocol defines finite disk, active-memory, render and fetch limits. Markdown
HTML is sanitized; standalone workspace HTML/scripts require isolated execution
and scoped broker reads, with no credentials/command bridge or automatic external
network access. Explicit external links open the system browser. Development-server
routes are explicit and workspace localhost is not client localhost.
Mermaid blocks render client-side with bounded syntax/layout/time/output and visible
error/source fallback. Editing source cancels stale render jobs. A renderer without
safe script isolation exposes passive HTML instead.

## Configuration and implementation boundaries

Client configuration owns appearance, key bindings, connection profiles and layout.
Daemon configuration owns listeners, origin policy, launch environment and resource
limits. Their `scryne` and `scryned` namespaces and overrides remain separate;
[discovery](scryned-protocol.md#routes-and-trust) defines daemon paths on all OSes.
Application-written state does not rewrite user settings except for an explicit
first-run starter file. Invalid settings must preserve usable prior state and
show an actionable error.

The shared client core owns protocol/reconnect/sync/control and editing recovery
policy. Platform adapters supply networking, clocks, credentials, durable storage
and render isolation. UI frameworks supply presentation. `scry` exercises daemon
services before a desktop client is built on them; an independently implemented client tests
that the wire contract does not rely on Rust internals.

UI framework and terminal dependencies are integration-pinned. Keep Git and terminal
boundaries replaceable; review licensing and notices for every target before
release. Do not copy Zed application code. Current code and unrun checks remain
in the [handoff](handoff.md), not assertions of this target behavior.
