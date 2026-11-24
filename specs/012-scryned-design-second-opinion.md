# Second opinion — 012 scryned design

## Executive summary

- Independent read of the whole 012 package on branch `012-scryned-design` at
  `59439f4`: the spec, plan, questions 01, the [readiness review](012-scryned-design-final-review.md),
  the [architecture](../docs/daemon-architecture.md), the [0.2 protocol](../docs/scryned-protocol.md),
  the reconciled project docs, and the 011 spec/final review they supersede.
  The readiness review states that the same agent wrote and reviewed the docs;
  this pass is the independent one. Nothing was run; this is a design review.
- The direction is right. WebSocket plus JSON-RPC, daemon authority over the
  workspace, durable workspace identity, operations with durable outcomes, the
  five-second input lease, protected bootstrap with labeled revocable tokens,
  and equal standing for Linux, macOS and native Windows all fit the goal of a
  daemon that is the ADE with clients on many operating systems.
- The package is not ready to turn into an implementation spec as written. Two
  findings are blocking: the `screen-v1` cell encoding cannot meet its own
  limits for ordinary terminal sizes (S1), and the daemon-issued file identity
  turns the most common agent edit into a conflict prompt instead of the merge
  path the owner chose in Q9 (S2). Four more change the shape of the next cycle:
  the client is not thin (S3), ADE services are the least specified part (S4),
  per-keystroke input needs two round trips and a durable record (S5), and the
  separate bootstrap-secret path should go in favour of a daemon CLI token
  command (S6, owner decision).
- Owner responses of 2026-11-22 are folded in: client profiles with a genuinely
  thin minimum (S3), a full ADE service command list derived from the desktop
  code (S4 and the [inventory](#ade-service-inventory-and-command-list)), and
  the token CLI instead of bootstrap (S6).
- Applied 2026-11-23: the [architecture](../docs/daemon-architecture.md),
  [protocol](../docs/scryned-protocol.md) and new [client editing](../docs/client-editing.md)
  documents now reflect S1–S12 and the command list. Terminal input became a
  per-attachment binary stream (no base64, no round trip), which also removed
  S5 and S9 as separate issues.
- Recommendation: one more documentation pass on the two design docs to fix
  S1–S8 and the gaps in the register, then author the implementation spec as a
  vertical slice (transport, auth, operations, sync, terminals) rather than a
  spec against the whole package.

## What 012 gets right over 011

| Area | 011 | 012 | Assessment |
| --- | --- | --- | --- |
| Wire | Private framed envelope over Unix socket/stdio | WebSocket + JSON-RPC 2.0, binary stream frames | Correct for browser, phone and second-language clients |
| Trust | Peer UID on a socket | Protected bootstrap, labeled tokens, lineage revocation, Origin allowlist | Matches Q5/Q6; coherent threat model |
| Requests | One reply per request, lost create silent (T13) | Operation identity, admission/outcome, `unknown` disposition, lookup | Solves T13-class problems generally |
| Control | Newest attach controls (I/T findings) | Deliberate input acquires, explicit takeover, 5 s lease, generations | Matches Q3; serialization rules are precise |
| Lifecycle | 10-minute idle exit, session state removed on exit | Idle daemon persists, exit/attention outlive bounded history | Matches Q1/Q4 |
| Sync | All-sessions listing (T12) | Snapshot pages + journaled events + resync | Fixes the oversized-listing class |
| Files | Desktop-owned, mtime probe | Daemon file service, exact-byte SHA-256, conditional reads/saves, honest race limits | Right boundary; see S2 for identity |

The honesty about what filesystems and operating systems cannot promise is a
strength throughout: checked reads, no cross-host transactions, sign-out
survival as deployment evidence, daemon crash marks sessions lost.

## Significant findings

Severity: **Blocking** means the next implementation spec should not be written
against the text as it stands; **Shape** changes what the next cycle builds;
**Fix** is a contained correction.

### S1 Blocking — `screen-v1` cannot fit its own limits at ordinary sizes

The checkpoint sends every cell as
`{"text":" ","width":1,"foreground":"default","background":"default","flags":[],"link":null}`,
92 bytes with its comma. The protocol caps a complete checkpoint at 32 MiB,
an `Update` record at 1 MiB, the per-session delta ring at 8 MiB / 30 s, and
disables compression in 0.2. Arithmetic against those numbers:

| Terminal | Primary screen | Primary + alternate | Scrollback rows that fit 32 MiB | Full-screen redraw `Update` |
| --- | --- | --- | --- | --- |
| 80×24 | 172 KiB | 345 KiB | ~4,500 of the promised 10,000 | 172 KiB |
| 200×50 | 898 KiB | 1.8 MiB | ~1,700 | 898 KiB (limit 1 MiB) |
| 250×60 | 1.3 MiB | 2.7 MiB | ~1,300 | 1.3 MiB, over the limit |

Consequences: the 10,000-row scrollback promise is unreachable at common
widths; a full-screen TUI redraw (Claude Code, vim, less) at a large terminal
exceeds one `Update` and therefore forces a replacement checkpoint per frame;
a few redraws per second exhaust the 8 MiB history ring, so any viewer that
is briefly slow gets `historyLost` and another multi-megabyte checkpoint. The
`stream.credit` window is 256 KiB, so output at these rates also costs tens of
credit requests per second per terminal, which collides with the 100 req/s per
connection limit (S7). None of this is a tuning problem: the encoding is roughly
50× the raw byte stream 011 carried.

Keep the model (daemon owns the emulator, client needs no parser; that is what
makes thin clients possible) and fix the encoding:

- Rows as a string plus attribute runs (`{text, runs:[{len, fg, bg, flags}]}`),
  omit default attributes and `link: null`, encode flags as a small integer.
  A plain 200-column row becomes ~220 bytes instead of 18 KiB.
- Allow `permessage-deflate` or a negotiated per-stream compression capability.
- Make the checkpoint carry scrollback lazily: ship the screens first, let the
  client page scrollback with a bounded range request, and drop the 10,000-row
  figure from the checkpoint promise.
- Re-derive `checkpointBytes`, `terminalHistoryBytes` and the per-update limit
  from the new encoding, and add a 200×50 Claude Code redraw to A19.

### S2 Blocking — daemon file identity fights the common agent edit

`FileRef.fileId` is a daemon logical identity that "internal Save preserves;
external replacement does not," and a "replacement at the same path" must
"show identity change even when hashes match; retain draft and require explicit
target reconciliation." Claude Code's file writes, `git checkout`, `rustfmt`,
`prettier`, `sed -i` and most editors publish by writing a temporary file and
renaming it into place, which changes the inode/file index. Under this rule the
ordinary case of "an agent edited a file I have open" surfaces as an identity
prompt, not the automatic preview reload or the undoable merge preview the
owner decided on in Q9. It also means `file.watch` reports `replaced` for those
writers and "watches do not follow a replacement as though it were the original."

Recommendation: for editing, the identity of a regular file is its workspace
location. Inode/file-index continuity is advisory: use it to detect renames and
to label a watch event, never to demand reconciliation at the same path. Reserve
`identity: uncertain` for the cases it was meant for (unobserved rename of the
open file away from its path, symlink/reparse retargeting). Save preconditions
already rest on revision and digest, so nothing in conditional saves weakens.
Rewrite the "Replacement at the same path" row and the `file.locate
previousFileId` text accordingly, and add a matrix case: agent rewrites an open
file via rename-into-place; preview reloads, edited file gets a merge preview.

### S3 Shape — the client is not thin

The spec's goal is "a relatively thin UI." The shared client core as specified
owns: a 1 GiB journaled recovery store with two-second checkpoints and crash
accounting; a reference-counted disposable cache with LRU, TTL and dead-run
heartbeats; the operation journal committed before transmission; hash-first
reconciliation and three-way merge; the `screen-v1` renderer; a Mermaid worker
pool with watchdog; a sandboxed HTML renderer with a five-second kill. R6.3
requires that a second-language client be designed from the reference alone,
so every client language reimplements this. A phone or browser client built to
this contract is a large project, and the 46-case matrix applies to each one.

Owner decision (2026-11-22): a client need not be thin, but it does not have to
be as thick as the ideal client. The minimal client skips Mermaid, the HTML
sandbox and the rest; a genuinely thin client (phone, second-language proof)
must be possible. Define client profiles as negotiated capabilities:

| Profile | Must implement | Suitable for |
| --- | --- | --- |
| Viewer/CLI | initialize, heartbeat, sync, terminal attach/input/control, attention actions, read-only file stat/read, project listing | `scry`, phone, first browser UI, second-language proof |
| Editor | Viewer plus saves, recovery store, merge, deletion restore, project/session mutations, Git read | Desktop clients |
| Preview | Editor plus scoped previews, caches, HTML/Mermaid isolation | Desktop clients with rendering |

The daemon contract does not change; the docs and matrix gain a column saying
which profile each case belongs to, and the second-language proof (A04) is
scoped to the Viewer profile.

### S4 Shape — the ADE services are the least specified part

The daemon is meant to be the ADE. The protocol defines eleven terminal methods,
five file methods, three scope methods and four credential methods, and
leaves Git, search and monitoring as one table row each: "extensions, not
unspecified methods clients may call." Projects have `project.put` only. There
is no way, from the protocol alone, to:

- turn a native directory the user picked into a root and attach it to a
  project (`file.locate` registers a *file's* parent "as a standalone root";
  directories and project roots have no method), so New project is not
  implementable;
- remove a project or move a session between projects;
- distinguish read from dismissed attention, which [design.md](../docs/design.md#attention)
  and specs 006/010 require ("read and unread remain distinguishable", Done
  rows "until dismissal") — the `attention` row has only `acknowledged`; 011's
  `session.status` mark-read / dismiss / clear / start-agent semantics are gone
  and not listed as superseded;
- clear a terminal (spec 009 R5.4, 011 `session.clear`), also absent and not
  listed as superseded;
- know what `terminal.create env` means (full environment or additions) or how
  a service-started daemon with no login environment gives agents `PATH`,
  `SSH_AUTH_SOCK`, locale and shell init. This is the classic daemon problem
  and it decides whether agents launched by the daemon work at all.

Meanwhile roughly forty percent of the architecture and protocol text covers
client-side editing recovery, preview caches, navigation history, deletion
restoration and Mermaid limits — behavior the ownership table assigns to the
client and outside daemon authority. The weight is inverted relative to the
stated goal. Recommendation: move R4.6–R4.11 and the file-interaction table into
a separate client-editing design document, and spend the recovered budget on a
first-class project/root/session-membership contract, the attention state model,
launch environment, and at least the read side of Git status and search as
real methods (the desktop already has porcelain v2 status and discovery to
transcribe).

Owner decision (2026-11-22): define the ADE services. Creating a project,
defining its folders, opening terminals and agents, attention notifications and
Git all belong to `scryned`, many operations are associated with a project, and
the protocol needs the full command list. The
[inventory and command list](#ade-service-inventory-and-command-list) below is
that list, derived from what the desktop does today.

### S5 Shape — per-keystroke input is two round trips and a durable record

"Control JSON never contains file or input bytes," so one keystroke is
`upload.open` → binary frame → `event.streamComplete` → `terminal.input` →
response: two full round trips before the PTY sees the byte, versus one data
frame in 011. Over SSH or Tailscale to a remote host at 50 ms that is 100 ms+
of added latency per key, and every input is also a mutation that the daemon
"persists before side effects" with a 24-hour record. `operationRecords` is
100,000 with "no unexpired record eviction" and "full storage refuses new
mutations," so a day of typing across a few terminals can stop input. Input is
also the one operation the design says must never be replayed, so durable
deduplication buys little.

Recommendation: `terminal.input` carries up to `terminalInputBytes` (4 KiB)
inline as base64url, is admitted under the lease/generation rules, and is not a
retained operation (short in-memory dedup window only, no journal). Keep the
upload path for pastes above the inline bound. Reconsider `operationEpoch`
(S8) in the same pass.

### S6 Shape — bootstrap: replace the bootstrap secret with a daemon CLI token command

The design has a separate bootstrap path: a 256-bit secret file that `scry`
reads as the same OS user and presents with `auth.kind: "bootstrap"` on the
pinned loopback listener, plus `credential.reset` as a bootstrap-only method.

Owner decision (2026-11-22): a second authentication path for the local `scry`
is extra work for little gain. `scryned` gets a CLI command that creates a
labeled token and prints it to stdout. The developer copies it, starts the
daemon (or it is already running) and signs `scry` in with that token. From
then on `scry`, like any authenticated client, issues further tokens over the
connection. Consequences for the design docs:

- Remove the bootstrap secret, `auth.kind: "bootstrap"`, the "loopback listener
  without Origin" special case and `credential.reset`. One token kind, one
  authentication rule for every route.
- Add `scryned token new --label <text>`, `scryned token list` and
  `scryned token revoke <id|--all>` operating on the daemon's protected
  credential store. Settle one detail in the protocol text: when a daemon is
  running, the CLI either hands the request to it over the local endpoint or
  writes the store under the daemon's lock and the daemon reloads the store on
  an authentication miss. The second is simpler and has no chicken-and-egg.
- `scry login <url-or-profile>` stores the token in OS credential storage under
  the client's connection profile, as the architecture already describes for
  native clients.
- A local-CA or trusted-certificate story is still owed for a browser client on
  the same machine, since a browser cannot use the native pin. For private
  access name `tailscale cert` / Tailscale Serve, which supplies a trusted
  certificate for the node's MagicDNS name.

A Unix-socket or named-pipe listener for the local route (peer credentials, no
TLS) remains an optional simplification the implementation spec may take; it is
not required by this decision and is not re-raised here.

### S7 Fix — stream credits and the request rate limit collide

`requestsPerSecond` is 100 per connection with burst 200 and "repeated abuse
closes 1008." `stream.credit` is a request, the window is 256 KiB, and a busy
terminal (even after S1) plus a file download plus heartbeat plus input can
exceed that honestly. Exempt `stream.credit`, `connection.ping` and
`terminal.input` from the rate limit (they are already bounded by window and
lease rules), or raise the default window to a few MiB with per-connection
accounting.

### S8 Fix — `operationEpoch` taxes every client for a rare edge

Every mutation needs an epoch from `operation.epoch`, valid ten minutes and
scoped to the incarnation; a client idle for ten minutes pays an extra round
trip before its next keystroke or save, and every client carries the epoch state
machine. Its purpose is to stop a retry of an operation whose 24-hour record
expired from becoming new work. A correct client already knows a pending
operation is more than a day old and must reconcile rather than retry; the
epoch only protects against an incorrect client. Suggest dropping it, or
folding it into the operation ID (client-generated ID with a daemon-checkable
incarnation prefix) so no extra request or expiry handling exists.

### S9 Fix — lease boundary causes typing hiccups unless the client retries

At the five-second deadline the generation increments before any request is
checked, so a holder's own keystroke that arrives at 5.1 s fails with
`conflict`. The text says a "fresh deliberate input" can then acquire, and
"never replay uncertain input," but this failure is certain (disposition
`none`). State explicitly that the shared client core retries a `conflict`
with disposition `none` on its own expired generation with `acquireIfFree`,
or let `acquireIfFree` also mean "my connection was the last holder and the
terminal is free." Otherwise every pause longer than five seconds drops the
next character to a Take control prompt.

### S10 Fix — deadline cap and session cap will bind on ADE workloads

`deadlineMs` is 1..120000 for every mutation. Git fetch/clone, a long test run
exposed as a job, or `terminal.end` graceful waits cannot exceed two minutes.
Make the cap per method family. `sessions` defaults to 128 live processes; the
reference workflow has ~200 repositories, several agents, tunnels and `monitor`
profiles, so 128 is a plausible ceiling to hit. Both are configurable; the
defaults should match the requirements document.

### S11 Fix — upgrade ends every session, and the docs do not say so

An idle daemon never exits, one daemon holds the workspace lock, and a
replacement acquires it only after the retired process drains, which waits for
sessions to end. Upgrading the daemon therefore ends every agent session. That
is the same as 011 and inherent without process handoff, but for a long-lived
daemon that is the ADE it is a real cost. State it plainly in the lifecycle
table, and record as a future extension that Unix daemons could hand PTY and
listener descriptors to a replacement (`SCM_RIGHTS`), which Windows cannot.

### S12 Fix — regressions from 011 not listed as superseded

The readiness review's superseded list omits: `session.clear`; `session.status`
mark-read/dismiss/start-agent; the controller answering OSC 4/10/11 colour,
OSC 52 clipboard and pixel-size queries (0.2 lists `clipboard` only as a
limitation and is silent on colour queries, which TUIs use to pick themes);
focus in/out input even though `focusEvents` is in `modes`. Each needs a
decision: keep, drop, or extension.

## ADE service inventory and command list

Source: a read of the desktop code at `59439f4` (`app/src/workspace/*`,
`app/src/panels/projects/*`, `app/src/panels/file*`, `app/src/documents.rs`,
`app/src/sessions/*`, `app/src/panels/inbox/*`, `app/src/config.rs`,
`crates/scryne-status`, `crates/scryned`). Today `scryned` owns only terminal
sessions and the status state machine; every project, folder, Git, file,
preview and launch operation runs in the desktop process. Nothing below is
implemented in the daemon.

### What the desktop does today that belongs to the daemon

| Area | Desktop today | Where | Daemon in 0.2 |
| --- | --- | --- | --- |
| Projects | `{id: u64, name, items: [PathBuf]}` in `<state>/workspace.json`, written in place on every change; items are folders or files, any overlap allowed; auto-prune when no item and no session; a session's project is a field in its `ShellSpec`, copied once into opaque daemon `meta` and left stale afterwards | `workspace/projects.rs`, `sessions/terminal.rs:713-720` | `project` rows with revisions; `session.projectId` a daemon field; items become roots and file refs |
| Folder tree | Lazy one-level `read_dir`, hides `.git`, marks repositories, follows symlinks; one non-recursive `notify` watch per listed directory, 60 ms debounce, rescan on overflow; selection follows rename pairs | `panels/projects/model.rs`, `watch.rs` | `file.list` plus directory watches |
| Repository discovery | Breadth-first walk per folder, depth 6, 20,000-dir budget, 2 s deadline, skips dot-dirs and a heavy list, never follows symlinks, stops at a repo; "stopped in" placeholder | `panels/projects/discover.rs`, `config.rs:121-134` | `repository` rows; discovery settings move to daemon settings |
| Git status | `git -C <repo> --no-optional-locks status --porcelain=v2 --branch -z --untracked-files=normal`; `remote`; `rev-list --count HEAD --not --remotes`; operation-in-progress from git-dir files; worktree `commondir`; 10,000-entry cap; 250 ms debounce; 2 s poll of 13 git-dir files; sweep every 60 s focused / 5 min unfocused; ≤ 8 concurrent, no timeout, only a "slow" flag; priority tiers | `panels/projects/git.rs` | `repository` rows and `git.status`; poll/sweep rates become subscription-driven |
| Git diff | `rev-parse`, `ls-files`, `cat-file -e HEAD:`, `check-ignore`, `diff --unified=100000000 HEAD -- <file>`, index diff when no HEAD, `--no-index /dev/null` for untracked, staged-rename detection; disk vs HEAD only, never staged-only or a range; deleted-file diff | `panels/file/git.rs` | `git.diff` streamed patch with explicit target |
| Git writes, review marks | None exist (stage, unstage, revert, commit, viewed marks are design targets only) | — | Later slice, explicit operations |
| Documents | Whole-file `std::fs::read` on the UI thread, UTF-8 only, BOM/CRLF/LF detection, full bytes kept for change detection, 1 s metadata poll of every open document, direct non-atomic `fs::write`, `force_save`, reload, conflict banner, quit discards | `documents.rs` | `file.stat/read/save/watch` as designed; client keeps buffer, undo and recovery |
| File routing | Extension plus first 8 KiB sniff for text/binary/image/HTML/media; `exists()` | `panels/route.rs` | `FileVersion` gains a content-kind hint |
| Picker | Open panels, detached sessions and commands only; typed path checked with `canonicalize`/`is_file` per keystroke; no file index | `picker.rs` | `search.names` for unopened files |
| Previews | Markdown preview from the buffer; images resolved against the document directory from local disk; links opened with `is_file` check; loopback HTTP server with per-run UUID tokens scoped to the outermost project folder; native webview | `panels/file/preview.rs`, `panels/browser/*` | Only confined file serving moves: `scope.open/resolve/close` and `file.read` within a scope of roots. The webview, Markdown renderer, link opener, navigation and caches stay in the client (owner decision 2026-11-24) |
| Launch profiles | `settings.jsonc` profiles (`command`, `program`, `shell`, `agent`, `resume*`, `restore`, `monitor`, `watch`, `icon`, `label`, `color`, `area`, `shift_enter`); resolved to argv/cwd/env in the UI; `~`/`$VAR` expanded from the UI's environment; `$SHELL -l` default; first-run probe runs `$SHELL -l -i -c 'command -v …'` to find installed agents | `config.rs:138-205`, `sessions/launch.rs` | Profiles are launch data for the daemon environment: `profile` rows, resolution in the daemon |
| Command typing | After `session.create` the UI waits for first output then 1 s quiet (max 5 s) and types `command\r`; skipped on reattach | `sessions/launch.rs:143-150`, `terminal.rs:1028-1045` | Daemon types the command; it already observes the PTY |
| Agent resume | Conversation id is a UUID the UI generates and injects via `{agent_session}`; relaunch decision (`resume`, `resume_fallback || `, `resume_pick`, `resume_latest`, `restore: ask/shell`) made in the UI; Restart/Resume banner sends `start-agent` then types | `sessions/restore.rs`, `sessions/launch.rs:43-46` | `terminal.resume` with the decision computed in the daemon from the profile and recorded conversation id |
| Session restore | At launch, saved sessions the daemon lacks are recreated automatically under the same session id | `workspace/layout.rs:116-139`, `panels/terminal/mod.rs:230-255` | Superseded: explicit `terminal.resume` only |
| Environment | Child gets daemon environment plus `TERM`, `COLORTERM`, `SCRYNE_SESSION_ID`, `SCRYNE_PROTOCOL`, `TERM_PROGRAM*`; the daemon inherits whatever environment the UI had, including the `CLAUDECODE` scrub | `sessions/launch.rs:116-138`, `crates/scryned/src/pty.rs` | Daemon defines its launch environment (see decisions) |
| Status machine | Daemon-owned `Model` per session: states Unknown/Working/NeedsPermission/NeedsInput/NeedsAuth/Done/Error/Idle/Exited, sources, separate `unread`, OSC 7501 agent records (≤ 256 per session), OSC 3008/7 cwd and command boundaries, bell, watch rules with `until`, `monitor` exit mapping, typing clears; focus never reaches the daemon so its focus-suppression is dead | `crates/scryne-status/src/status.rs`, `crates/scryned/src/session.rs` | Keep; expose as the `attention` row value instead of a boolean |
| Status actions | `session.status`: `mark-read`, `dismiss` (Done/Exited → Idle), `clear` (needs-*/Error → Idle), `start-agent`; `session.clear` resets the emulator and re-checkpoints | `scryne-protocol/src/message.rs:205-210, 344-347` | Restore all five as methods |
| Inbox | Rows derived from status: NeedsYou (needs-*/Error), Done (Done, unread Exited); grouped by project; Dismiss all Done; read/dismiss state lives in daemon memory only and is lost on daemon restart | `panels/inbox/model.rs` | Attention persists in the daemon store |
| Hooks | None implemented; no hook channel | — | `session.report` method for hooks and `scry report` |
| Daemon control | Find `scryned` beside the app or on PATH, auto-start, `client-id` file, Stop/Retire menus, logout warning via `loginctl`, multi-level socket probe | `sessions/daemon.rs`, `workspace/daemon.rs` | `daemon.inspect/stop/retire` as designed; client-id becomes `installationId` |
| Stays client-side | Layout, tabs, splits, pins, focus mode, picker over open panels, Next attention ordering, label/icon derivation, clipboard and colour query replies, mouse and key encoding, theme | `workspace/*`, `panels/terminal/*`, `attention.rs` | Presentation |

Two things the inventory exposes that the design docs state as current product
behavior but the code lacks: hook installation with a settings diff, and
Markdown comment/checkbox insertion. The handoff correctly lists them as
targets; design.md should not describe them in the present tense.

### Proposed command list

Conventions follow the protocol: `Mutation fields` means `operationId`,
`deadlineMs` and (if kept) `operationEpoch`; `Page fields` means
`cursor?`/`limit?`; rows arrive through `state.subscribe` kinds; P = client
profile that must implement it (V viewer, E editor). Existing 0.2 methods are
listed only where they change.

**Rows (`state.subscribe` kinds).** Core: `project`, `root`, `session`,
`attention`, `repository`, `profile`.

| Row | Value |
| --- | --- |
| `project` | `{name, items: [{kind: "root", rootId} \| {kind: "file", file: FileRef}], meta, createdAt}`; order is significant; overlap allowed; no auto-prune (the daemon never deletes a project implicitly) |
| `root` | `{displayPath, platform, caseSensitive, exists: boolean, repositoryId: Id\|null}` |
| `session` | As 0.2 plus `profileId: Id\|null`, `agentConversationId: string\|null`, `liveCwd: Location\|null`, `label: string\|null` (user title), `startedAt`, `lastFocusedAt: Time\|null` (client-reported, informational) |
| `attention` | `{sessionId, status: "unknown"\|"working"\|"needsPermission"\|"needsInput"\|"needsAuth"\|"done"\|"error"\|"idle"\|"exited", source: "shell"\|"report"\|"inferred"\|"pattern"\|"bell"\|"command"\|"typing"\|"exit"\|"manual", unread: boolean, isAgent: boolean, app: string\|null, message: string\|null, since: Time, exit: object\|null}` — the status model as it exists, persisted |
| `repository` | `{rootId, location, head: string\|null, detached: boolean, upstream: string\|null, ahead: Count\|null, behind: Count\|null, localOnly: boolean, operation: "none"\|"merge"\|"rebase"\|"cherryPick"\|"revert"\|"bisect"\|"conflict", counts: {staged, unstaged, untracked, conflicts}, truncated: boolean, observedAt: Time, slow: boolean}` |
| `profile` | `{name, kind: "terminal"\|"agent"\|"program", command, program, shell, resume, resumeFallback, resumePick, resumeLatest, restore, monitor, watch: [WatchRule], icon, label, color, area, shiftEnter}` — read from daemon settings; revision changes on settings reload |

**Projects and roots (P: list V, mutate E).**

| Method | Params | Result / effect |
| --- | --- | --- |
| `root.add` | Mutation fields; `nativePath: string` or `location: Location` | `{root: Row}`; canonicalizes on the daemon, idempotent for the same directory; starts repository discovery for it |
| `root.remove` | Mutation fields; `rootId, expectedRevision` | `{removed: true}`; conflict while any project item references it |
| `project.put` | Mutation fields; `projectId, expectedRevision\|null, value` | `{row: Row}` (exists); create when null; items validated against roots/files |
| `project.remove` | Mutation fields; `projectId, expectedRevision, sessions: "refuse"\|"orphan"\|"end"` | `{removed: true}`; `refuse` conflicts while any session belongs to it; `end` requires the session list in details as `daemon.stop` does |
| `session.move` | Mutation fields; `sessionId, expectedRevision, projectId` | `{row: Row}`; the only way a session changes project |
| `file.list` | Add to result entries: `repositoryId?: Id`, `hidden: boolean`, `symlinkTarget?: Location` | Tree listing one level |
| `file.watch` | Accept directory locations; new event kinds `childAdded`, `childRemoved`, `childRenamed {from, to}` | Replaces the per-directory `notify` watches |

**Launch and sessions (P: V except where noted).**

| Method | Params | Result / effect |
| --- | --- | --- |
| `terminal.create` | Mutation fields; `projectId, cwd: Location, size, meta`, and exactly one of `profileId: Id` or `argv: [string]`; optional `env: object` (additions), `command: string\|null` (typed after prompt), `watch: [WatchRule]`, `agent: boolean`, `monitor: boolean`, `label` | `{sessionId}`; the daemon resolves profile to argv in its environment, expands `~`/`$VAR` there, types `command` after first output and 1 s quiet (max 5 s), generates `agentConversationId` when the template uses `{agent_session}` |
| `terminal.resume` (E) | Mutation fields; `sessionId` (exited or lost), `mode: "resume"\|"restart"\|"shell"\|"auto"`, `projectId?` | `{sessionId: Id}` new session; `auto` applies the profile's `restore`/`resume*` rules with the recorded conversation id; result `details` says which line was typed; never reuses the old session id |
| `terminal.clear` | Mutation fields; `sessionId, expectedRevision` | `{cleared: true}`; resets emulator and issues a replacement checkpoint to every attachment (011 `session.clear`) |
| `terminal.rename` | Mutation fields; `sessionId, expectedRevision, label: string\|null` | `{row: Row}`; null restores the automatic label; separate from opaque `meta` |
| `terminal.startAgent` | Mutation fields; `sessionId, expectedRevision` | `{row: Row}`; marks the session as an agent awaiting its command (011 `start-agent`) |
| `terminal.focus` | `sessionId, focused: boolean` (no operation record) | `{ok: true}`; lets the daemon apply its existing focus-suppression and monitor "while elsewhere" rules; clients may instead keep calling `attention.markRead` |
| `profile.list` | Page fields | Rows; `profile.probe {}` (E) → `{available: [name]}` runs the daemon-environment login-shell `command -v` probe the starter uses today |

Terminal lifecycle, attach, input, control, resize, end and remove stay as
specified in 0.2 after S1, S5 and S9.

**Attention (P: V).**

| Method | Params | Result / effect |
| --- | --- | --- |
| `attention.markRead` | Mutation fields; `sessionId, expectedRevision` | `{row: Row}`; `unread=false` |
| `attention.dismiss` | Mutation fields; `sessionId, expectedRevision` | `{row: Row}`; only Done/Exited → Idle/manual, unread cleared; conflict otherwise |
| `attention.clear` | Mutation fields; `sessionId, expectedRevision` | `{row: Row}`; only needs-*/Error → Idle/manual |
| `attention.dismissAll` | Mutation fields; `projectId?: Id, status: ["done", "exited"]`, `expectedSequence: U64` | `{rows: Count}`; the Inbox's Dismiss all Done; conflicts if attention changed since the client's sequence |
| `session.report` | Mutation fields; `sessionId, state: "idle"\|"working"\|"blocked"\|"done"\|"error"\|"clear", kind?: "permission"\|"question"\|"auth", app?, id?, message?, title?` | `{row: Row}`; the OSC 7501 report as a method, for hooks and `scry report`; same record rules; `SCRYNE_SESSION_ID` identifies the session, authentication is the ordinary token |

Replace the 0.2 `attention.ack {acknowledged}` with the four actions above; a
single boolean cannot carry read versus dismissed.

**Git (P: E; read methods V-optional).**

| Method | Params | Result / effect |
| --- | --- | --- |
| `git.discover` | Mutation fields; `rootId` | Operation; bounded walk with the daemon's `discovery` settings (depth, dir budget, excludes, deadline); creates/updates `repository` rows; `value: {found: Count, stoppedIn: Location\|null}` |
| `git.refresh` | `repositoryId?: Id` (none = all), no operation record | `{queued: Count}`; the manual Refresh button |
| `git.status` | `repositoryId`, Page fields, `filter?: "all"\|"staged"\|"unstaged"\|"untracked"\|"conflicts"` | Items `{path: Location, status: "modified"\|"added"\|"deleted"\|"renamed"\|"untracked"\|"conflict", staged: boolean, unstaged: boolean, from?: Location}`; bound to the row's revision; `truncated` when over the entry cap |
| `git.diff` | `repositoryId, path: Location, target: "head"\|"index"\|"worktree"\|{range: {from, to}}`, `context?: Count` | `{patch: Stream, binary: boolean, ignored: boolean, untracked: boolean}`; unified patch text; whole-file context when `context` is null; deleted and renamed files supported |
| `git.log` | `repositoryId, range?: string, path?: Location`, Page fields | Items `{oid, parents, author, date, subject}`; needed for unpushed review |
| `git.worktrees` | `repositoryId` | `{worktrees: [{location, head, branch, bare}]}` |
| `git.stage` / `git.unstage` | Mutation fields; `repositoryId, expectedRevision, paths: [Location]` or `hunk` | `{row: Row}`; `expectedRevision` of the repository row; conflict if status changed |
| `git.revert` | Mutation fields; `repositoryId, expectedRevision, paths, confirm: true` | `{row: Row}`; destructive, explicit confirmation field |
| `git.commit` | Mutation fields; `repositoryId, expectedRevision, message, amend: boolean, signoff: boolean` | Operation; `value: {oid}`; hook output on a stream; `partial`/`unknown` on hook or lock failure |
| `git.exec` (later) | Mutation fields; `repositoryId, argv` from an allowlist (`fetch`, `push`, `worktree add/remove`) | Operation with streamed output; the developer's delivery gates remain policy in the client |

Polling and sweeps: the daemon polls git-dir stamps every 2 s and sweeps every
60 s only while at least one subscription includes `repository`; otherwise
every 5 min. Concurrency and the 10,000-entry cap become daemon limits
(`gitConcurrency`, `gitStatusEntries`); a run over `gitSlowMs` sets `slow`, and
a run over its deadline is killed and reported, which the desktop never does.

**Search (P: E; `search.names` V-optional).**

| Method | Params | Result / effect |
| --- | --- | --- |
| `search.names` | `projectId?: Id, rootIds?: [Id], query: string, limit?: Count` | `{items: [{file: FileRef, score: Count}], truncated: boolean}`; daemon-side index of names under roots with ignore rules; Quick open for unopened files |
| `search.text` | Mutation fields; `projectId?, rootIds?, query, regex: boolean, caseSensitive: boolean, includeGlobs?, excludeGlobs?, maxResults?` | Operation with a results stream of `{file, line, column, text}`; cancellable; `partial` when the cap is hit |

**Files (additions to 0.2).**

| Method | Params | Result / effect |
| --- | --- | --- |
| `file.stat`/`FileVersion` | Add `kind: "text"\|"binary"\|"image"\|"html"\|"media"\|"other"`, `encodingHint: "utf8"\|"utf8-bom"\|"unknown"`, `lineEndings: "lf"\|"crlf"\|"mixed"\|null` from an 8 KiB sniff | Replaces `route::classify` on the client |
| `file.mkdir`, `file.rename`, `file.delete` (E, later) | Mutation fields; locations, `expectedRevision` where a file is involved | Explicit operations; `delete` moves to the platform trash where available and reports `unsupported` otherwise |

**Daemon and settings.**

| Method | Params | Result / effect |
| --- | --- | --- |
| `daemon.settings` | `{}` | `{settings: object, revision}`; effective daemon settings (listeners, origins, limits, discovery, profiles, launch environment) with secrets omitted |
| `event.settingsChanged` | `{revision}` | After a reload; `profile` rows update through the journal |
| `daemon.environment` | `{}` | `{variables: [string]}` names only; lets a client show what agents will inherit without revealing values |

### Decisions the command list needs

| Decision | Recommendation |
| --- | --- |
| Where profiles live | In daemon settings. A profile names programs that must exist in the daemon environment, and the starter probe already asks that environment's login shell. Presentation fields (`icon`, `color`, `area`, `label`) ride along in the row; clients may override display locally |
| Launch environment | The daemon captures a login-shell environment once per start (`$SHELL -l -c env`, PowerShell/cmd equivalent on Windows) and uses it, plus settings `env`, for every launch. Service-started daemons otherwise have no `PATH`, `SSH_AUTH_SOCK` or locale. The `CLAUDECODE` scrub list applies here, not in the client |
| Session project | A daemon field changed only by `session.move`; `meta` stays opaque and never carries membership |
| Project pruning | Never implicit. The desktop's auto-prune becomes a client prompt |
| Attention persistence | Rows persist across daemon restart with their read/dismissed state; exit rows follow the 24-hour history rule |
| Git writes | Owner decision (2026-11-23): future work. 0.2 Git is read-only; stage, unstage, revert, commit, worktree add/remove, fetch and push form a later `git.write-v1` extension, with worktree creation the first write the ADE needs. Shaping scenario (2026-11-24): derive Project A into worktrees on a new branch as Project B, work it normally, then "finish worktree" merges every repository back, removes the worktrees and ends B; the extension needs merge, lineage and placement settings, and must stop on conflicts with B intact |
| `terminal.focus` | Offer it; a Viewer client may ignore it and use `attention.markRead` as the desktop does today |

## Smaller observations

- Reads cost four round trips (`stat`, `read`, `credit`, `finish`) because
  downloads "start with zero credit." Let `file.read` and `terminal.attach`
  accept an initial credit, and allow small reads (≤ 64 KiB) inline.
- `terminal.ready` could carry the verified digest and replace `stream.finish`
  for checkpoints.
- `Revision` is an opaque per-incarnation ID; after a daemon restart every
  cached revision is invalid and every client re-stats. A revision defined as
  `sha256 + length + identity` would be restart-stable and need no daemon table.
  Optional.
- Tokens have full authority, including issuing and revoking others. The phone
  is the weakest device; an optional viewer-only token (read, attach, input,
  no issue/revoke/save) is cheap and worth offering.
- Daemon TLS key and certificate generation, rotation and lifetime are not
  described.
- The acceptance matrix packs five to eight scenarios per row (A13 alone is
  dozens of tests). Tier it: a must-pass set for the first daemon release
  and a later set, with the client profile from S3 on each row.
- The protocol lacks one end-to-end cold-start walkthrough (discover →
  connect → initialize → epoch → subscribe → page → ready → attach → credit →
  finish → ready → input). The pieces exist in six sections; a second-language
  implementer should get it in one.
- Prose style across the new docs is lists of prohibitions ("never", "cannot")
  more than mechanisms. R2 asks that the docs implement without the design
  conversation; the prohibitions are checkable, the mechanisms are what get
  built.

## Consistency checks

| Check | Result |
| --- | --- |
| Lease rules, architecture vs protocol | Consistent (five seconds, generation on expiry, free when no controllers) |
| Exited history, architecture vs protocol | Consistent (24 h, 1 GiB, visible marker) |
| Hash-first reconnect, architecture vs protocol vs design | Consistent |
| Attention model, design.md vs protocol | **Contradiction**: design requires read vs dismissed; protocol row has `acknowledged` only (S4) |
| Unknown params rejected vs "minors only add fields" | Consistent only if clients gate every new field on the negotiated minor; say so |
| Save/Discard/Cancel and deletion rows across spec, architecture, protocol, design, requirements, decisions | Consistent, and repeated nearly verbatim in five documents; one normative home with links would cut maintenance |
| Readiness review traceability and link checks | Not re-run here; no broken local link encountered while reading |

## Verdict and recommended path

Go for the direction; no-go for authoring the implementation spec against the
current text. Suggested order:

1. Revise the two design docs for S1, S2, S5, S7, S8, S9, the S6 token CLI
   decision and the S4 gaps, adding the
   [service command list](#proposed-command-list) and settling its decisions
   table. Split client editing (R4.6–R4.11) into its own design document and
   add the profiles from S3. This is a documentation pass, not a new 012.
2. Author the implementation spec as a vertical slice: local socket + loopback
   WSS transport, initialize/heartbeat, operations without epochs, state sync,
   terminals with compact `screen-v1`, token issuance. Migrate the desktop's
   existing terminal path to it and ship `scry` on it. Validate with the
   Viewer-profile second-language client.
3. Next slices: project/root/attention services (the ADE core), then file
   service with conditional saves and the desktop editor on it, then previews.
   Windows daemon work starts at slice 2 because ConPTY and process handling
   touch everything after it.

The 011 owner checks (T9) and the inherited register stay open regardless; this
review closes nothing in them.
