# Scryne design: attention-first workspace on GPUI

Date: 2026-10-30. Prototype: `prototypes/gpui-trial` on branch `gpui-trial` at `d3086e9`.

This is a design proposal. Only the platform choice below is an owner decision. Everything else is a recommendation that the owner can change. Section 13 lists the decisions that need the owner.

## Status

### Decided by the owner (2026-10-30)

**Platform: GPUI.** In the owner's words: "I'll go with the gpui based tool rather than electron." Scryne is built on gpui-kit =0.8.1, which pins gpui-pre =0.3.10. This supersedes "Desktop platform: Electron" in [decisions](decisions.md).

### What the owner asked for

| Need | Owner's words | Where it is handled |
| --- | --- | --- |
| Speed | "something ready quickly so I can start using it and refine it as I go" | Section 10: small phases, each usable daily |
| Attention | "I need to see everything that needs attention in one place and make it clear when looking at individual panels that a tab need attention or had some change" | Sections 2 and 5: one Inbox panel and tab indicators |
| Projects | "not sure" | Section 1: not built now; nothing blocks adding them |
| Zed crates | "I might be ok with using zed crates rather than only gpui ones especially at first... I may get to the point where it matters I couldn't use zed crates for something closed source." | Section 8 and question 7 |
| Configuration | "gpui-shell from the kit might let us do wezterm like customizations with code. But I'm also good with declarative json config." | Section 9 |

### Recommendations in this document

None of these is decided, and each is cheap to reverse. Every threshold, key binding and module name below is a proposal until built.

- **Model.** Stable keys, derived attention, grouping by repository. Projects later, as a filter.
- **One Inbox panel** for everything that needs the owner: agents, repositories to review, and open files changed on disk.
- **OSC 7501 is the main agent status source.** OSC 3008 from the shell gives the cwd and command boundaries. Hooks add detail later. Watch patterns stay, labelled as weak.
- **Git:** discovery stops at a valid `.git`; status uses porcelain v2; refresh by polling, not inotify.
- **Markdown:** Source plus Preview now, with small edits from the preview in Phase 2. Whether that is enough is question 1.
- **No Zed crates in the MVP**, because nothing planned needs them.
- **Configuration:** declarative JSONC.
- **Phase order:** attention first, then Git review, then polish. Projects last.

### Evidence labels

| Label | Meaning |
| --- | --- |
| [read] | Read in the prototype at `d3086e9` or in the cargo registry sources while writing or reviewing this document |
| [measured] | Measured in this round's Git research on this machine. Fixture numbers are warm cache on tmpfs |
| [ran] | Observed by running a tool on this machine, in research or review |
| [docs] | Vendor documentation, as reported in research |
| [unverified] | Nobody has checked it, including inferences |
| [proposal] | A design choice that has not been built |
| [estimate] | Agent-assisted working days, not measured |

## The three candidate designs

Three designs were drafted and scored out of 40 (fit, speed to daily use, growth without rework, soundness).

| Design | Score | One line |
| --- | --- | --- |
| **MVP** (fastest path) | 34 | Short phases on real seams; attention split across two panels. **Recommended backbone.** |
| **Inbox** (attention first) | 32 | Best match to "one place"; week-long phases and inotify from day one. |
| **Projects** (projects first) | 26 | Good roll-up ideas, but makes projects structural while the owner is "not sure". |

Taken from the Inbox design: one Inbox panel, read vs resolved, stable ordering, the Changed files section, "since you looked" counts, viewed fingerprints, and the turn-scoped "N files changed" summary. Taken from the Projects design: a 1 s "seen" delay, no automatic relaunch, the Home project and a self-hiding rail for later, and a GNOME key-clash check.

## 1. Organizing model

### Stored objects

| Object | Stable key | Owner | Today |
| --- | --- | --- | --- |
| Root | canonical path from config (`~/src`) | config | the single command-line argument [read: `main.rs`] |
| Repo | `repo:<canonical worktree path>` | new `Repos` global | partly: `panels/explorer/git.rs::GitState` tracks listed repos [read] |
| Terminal session | `terminal:<uuid>` | `Sessions` global | `terminal:<n>`, where `n` restarts from 0 each run [read: `Sessions::next_id`] |
| Document | `file:<abs path>` | `Documents` global | yes [read: `documents.rs`] |
| Panel | the key of the object it shows | dock | yes. `ScrynePanel::key()` is also the attention key [read: `panels/mod.rs`] |

**Session identity changes in Phase 0.** `next_id` starts at 0 each run and is only raised to the largest restored id [read: `sessions/terminal.rs`]. After a layout reset, `terminal:3` is a different session from yesterday's, so read marks and agent conversation ids would attach to the wrong one. Give each session a random UUID, persist it in the layout, and use it for `SCRYNE_SESSION_ID`, read marks and Claude's `--session-id` (section 3). Do it before anything is persisted, to avoid a migration.

**Singleton keys.** The Explorer is keyed `explorer:<root>`, and `LayoutFile` stores one `root` and drops a layout saved for another [read]. With several roots: one Explorer keyed `explorer`, each root a top-level node; a layout file not keyed by root; Inbox instances keyed `inbox` and `inbox:<filter-name>`.

### Derived objects

These are computed, not stored:

- **Agent.** A session whose profile says `agent: true`, or that has reported `app=` over OSC 7501. It is a role a session has while a program runs in it.
- **Attention row.** Computed from the status of a session, repository or document, plus its read mark. Only read marks and review fingerprints are stored, so a lost or duplicated event cannot leave a stale *read* state. A lost *status* event is caught by the stale timeout, OSC 3008 `end`, or process exit.
- **Review.** A repository's `git status` plus per-file viewed fingerprints.

```text
Root ──discovers──▶ Repo ◀──cwd inside── Session   (follows the live cwd)
                     ▲
                     └──path inside── Document
Project (later) ──members/rules──▶ { Session, Repo, Document }   (a filter; owns nothing)
```

### Rules that keep projects a later add-on

From Phase 1 on [proposal]:

1. Every list takes a `Scope` argument: Inbox sections, the picker, title-bar counts. Until projects exist the only value is `Scope::All`.
2. Cross-references use the stable keys above, never entity handles.
3. Roots are a list in config. A command-line root means "add this root for this run".
4. Grouping goes through one function, `group_of(key) -> GroupLabel`: by repository now, by project then repository later. Sessions outside any repository group under "No repo".

**Projects, if added.** A project is a named saved scope: explicit members plus path rules. It filters the Inbox, the picker and the counts, and may carry a layout preset. An implicit **Home** project holds everything unassigned. The project **rail** stays hidden until a second project exists. The UI says "project", the owner's word; the glossary's "Activity" entry should be renamed to match.

### Startup with about 200 repositories and 10 agents

1. The layout is restored from `$XDG_STATE_HOME/scryne/layout.json` (today `./layout.json` or `$SCRYNE_LAYOUT` [read]).
2. Sessions start fresh. From Phase 2, Claude resumes its own conversation. Other agents come back as a shell in the same cwd, labelled "agent not running · Restart". Nothing relaunches by itself.
3. Discovery takes about 2 ms warm on the 200-repo fixture; budget about 0.1 ms per directory on a cold disk [measured, one data point].
4. A pooled `git status` sweep takes about 50 ms wall time warm for 202 repos [measured].
5. The Inbox lists only repositories that need review, with a footer such as `187 clean · 1 slow`. The Explorer lists only each root's top level; nothing else is walked or indexed.

## 2. Attention monitor

### Status vs read

Following the [glossary](glossary.md), **status** is the current condition and changes only when evidence arrives. **Unread** means "changed while you weren't looking". **Viewing clears unread. It never resolves a status:** focusing a blocked agent does not answer it.

The prototype does not separate these. `TerminalPanel::set_active` and the focus observers call `clear_attention`, which removes the whole entry [read: `panels/terminal/mod.rs`]. A watch-pattern "needs input" disappears as soon as its tab is shown.

**Scope limit.** Only sessions started inside Scryne are seen. Agents in VS Code, Claude Desktop or another terminal are invisible, because hook snippets are guarded by `SCRYNE_SESSION_ID` and the socket needs a per-session token. During the move to Scryne, that may be most of the owner's agents. Question 2 asks whether to report external sessions as read-only rows. If not, the Inbox is complete only once agents run in Scryne.

### Session states

The vocabulary is OSC 7501's plus Scryne's own states.

| State | Meaning | Entered by (strongest first) | Left when | Attention |
| --- | --- | --- | --- | --- |
| `unknown` | Alive, no report yet | spawn | any report | none; row shows "output 3s ago" |
| `working` | Running a turn or tool; optional progress | 7501 `working`; hook `UserPromptSubmit`/`PostToolUse` | another report; exit; 7501 `clear`; OSC 3008 `end`; OSC 133 `A` | none. After 30 min with no refresh: `working (stale?)` |
| `needs-permission` | Waiting for approval | 7501 `blocked:kind=permission`; hook `PermissionRequest` or `Notification permission_prompt` | another report from the same or a stronger source; exit | **amber** |
| `needs-input` | Asked the owner something | 7501 `blocked:kind=question`; hook `elicitation_dialog`/`agent_needs_input`; watch pattern | another report. From a pattern: also when Enter is typed | **amber** |
| `needs-auth` | Login or password needed | 7501 `blocked:kind=auth`; pattern with `state: needs-auth` | as needs-input | **amber** |
| `done` | Finished a turn the owner has not seen | 7501 `done`; hook `Stop`; 7501 `idle` directly after `working` (labelled "inferred") | typing in the pane; a new `working` | **green** while unread; once read it shows as "done 12m ago" in Idle |
| `error` | Failed and stopped | 7501 `error`; hook `StopFailure` | typing; a new `working` | **red** |
| `idle` | At rest, nothing unseen | 7501 `idle`; hook `SessionStart` | any report | none |
| `exited` | The PTY child exited | `TermEvent::ChildExit` [read] | restart or close | code 0: unread until seen. Non-zero or signal: **red**, except SIGINT, SIGTERM or SIGHUP after the owner typed in the pane (Ctrl+C), which count as a normal exit |

- **`idle` after `working` as done** covers agents that never send `done`. Which one Claude Code sends at the end of a turn has not been observed; only its idle handshake has [ran].
- **"The agent exited back to the shell"** is the OSC 3008 `end=` for the command that ran the agent, or 7501 `state=clear` (Codex sends it [read in Codex source, per research]). The session returns to `unknown`, not `exited`, because the shell is alive. This needs agents launched inside a shell (section 3).
- **BEL and OSC 9/777/99 are notifications, not states.** They set unread and a message. If the session is still `unknown`, they set `done (inferred)`. `OSC 9;4;…` is progress.

### Signal precedence

From the agents research, strongest first: hook or socket report (Phase 3); OSC 7501; OSC 9/777/99; BEL; watch pattern; heuristics (opt-in, non-agent terminals only, always labelled). OSC 3008 is not a status source; it supplies cwd and command boundaries.

A stronger source holds the status until it changes it, the process exits, or 30 minutes pass; weaker sources can still set unread. **Every status carries its `source`**, shown in the tooltip and status bar ("Needs permission · Claude Code via OSC 7501"). **Dedupe:** at most one unread bump per (session, state, kind) per 30 s.

### When unread clears

- After the panel has had keyboard focus in the active window for **1 s** (setting: `focus`, `visible` or `explicit`), or at once on typing. The delay stops Ctrl+Shift+A from marking items read as it passes. A session that reaches `done` while focused is never unread.
- Space on a row; "Mark all done as read" in the Inbox header.
- **Clear status** sets a stuck status to `idle` with source `manual`, because hooks can miss `SessionEnd` (Paradev has the same action [docs]).

### The Inbox panel

Panel type `scryne.inbox`. Sections in order, each with a count, each collapsible:

| Section | Contents | Order |
| --- | --- | --- |
| **Needs you** | needs-*, error, abnormal exits; repositories in conflict or mid-operation (Phase 2); open documents in disk conflict or deleted | **Oldest first, append only.** A row moves only when its section changes; re-sorting waits while the pointer is over the list |
| **Done** | done-unread, exited-0-unread | oldest first |
| **Repos to review** (Phase 2) | section 4 | priority, then repos with an agent in them, then most recent change |
| **Changed files** (Phase 2) | open documents changed on disk while unseen | oldest first |
| **Working** | working | by start time |
| **Idle** | idle agents and done-read agents; plain shells only if `monitor: true` | by name |

- **Agents are never folded**, since the owner asked to see all running agents. Idle agents get compact one-line rows. Only plain shells fold into a line of chips, above `inbox.fold_shells_above` (default 8).
- **Grouping** is by status. A "Group by repo" toggle, off by default, groups rows within each section by `group_of`.
- **Rows** are one line, about 24 px, so `uniform_list` works (the Explorer uses it for 5,000 rows [read]): status glyph, `name · repo`, detail (tool name, or the first line of the last message), time in state. Times update every 30 s.
- **Width.** The left dock is 272 px today [read], and a full repository row needs roughly 500 px [unverified]. Proposal: a 340 px default, truncating agent badges to glyphs first, then the branch, then the time. The tooltip has the full text.
- **Keys:** ↑/↓ or j/k, Enter jumps, Space marks read, →/← expand and collapse, `/` filters, Esc goes back. Phase 1c adds 1–9 (nth Needs-you row), `m` (mute), `r` (restart; asks first unless the session has exited) and `x` (dismiss).
- **Several instances** (Phase 1c), each with a section filter, for example "Repos to review" alone in the right dock. This replaces the MVP design's separate Changes panel.

### Other surfaces

| Surface | Phase | Content |
| --- | --- | --- |
| Tab indicators | 1a | Section 5 |
| Overflow chevron and collapsed areas | 1a | The highest-priority hidden glyph plus counts. Extends `Workspace::hidden_attention` and `chrome.rs::dock_toggle` [read] |
| Title bar | 1a | An amber "needs you" count and a green "done" count, replacing today's single count [read: `chrome.rs::title_bar`]. Clicking runs Next attention |
| Window title | 1a | `Scryne (2)` through `Window::set_window_title` [read: gpui-pre `window.rs`]. Ubuntu's dock shows icons, not titles, so this mostly helps Alt+Tab. A launcher count badge (Unity LauncherEntry D-Bus, read by Ubuntu Dock) is likelier to help [unverified]; later |
| Status bar | 1a | The focused session's status, detail and source |
| Desktop notification | 1a | Only while the Scryne window is unfocused. needs-* and error on by default, done off. Uses GPUI's `App::show_system_notification` with tags, so several within 10 s merge into "3 agents need you"; `on_system_notification_response` focuses the session [read: gpui-pre `app.rs`; the Linux backend uses notify_rust over D-Bus]. Whether a click can raise the window on Wayland is [unverified] |
| In-app toast | 3 | Only for sessions not on screen; at most 2; auto-dismissed after 6 s; never takes focus |
| Sound | 3 | Off by default |

Do not rely on urgency hints: `Window::request_attention` is a no-op on Wayland [read: gpui-pre-linux], and the owner's session is Wayland [ran]. Scryne never steals focus, reorders tabs, or opens a collapsed area by itself (brainstorm rules).

### Keyboard flow

All bindings are configurable. Ctrl+Shift chords work everywhere, including inside terminals [read: `actions.rs`]. The prototype already binds Ctrl+Shift+K, B, A, T, Q and W [read: `workspace/mod.rs::init`].

| Key | Action | Phase |
| --- | --- | --- |
| Ctrl+Shift+A | **Next attention**, in a new order: needs-* oldest first, then error, then done-unread, then changed files. Reveals the area and focuses the panel. Never changes a status | 1a |
| Ctrl+Shift+I | Focus the Inbox, revealing its area. Pressed again, return to the previous panel | 1b |
| Ctrl+Shift+E | Focus the Explorer. Ctrl+Shift+B toggles the area that holds it (section 6) | 0 |
| Ctrl+Shift+N | New session: pick a profile, then a repository or directory | 1b |
| Ctrl+Shift+Alt+A | **Back** to where you were before the last jump (20-entry history) | 1c |

**Checked on the home machine** [ran: `gsettings`]: IBus Unicode entry is Ctrl+Shift+U, so Scryne avoids it. IBus emoji uses Super+period and Super+semicolon, so Ctrl+Shift+E is free. GNOME's workspace switch is Super+Home; no Ctrl+Alt+digit binding exists. Phase 0 checks the work machine.

**Working loop.** The amber count appears. Ctrl+Shift+A goes to the oldest blocked agent. Answer it, and press again. When the amber count reaches 0, the same key walks the done agents.

**With 10–30 agents** the Inbox re-renders at most 10 times per second, and OSC parsing runs in the existing reader thread with no polling. Phase 1c tests 20–30 scripted sessions.

## 3. Agent integration

### What the terminal sees today [read]

- `WatchReader::read` in `sessions/terminal.rs` tees each PTY read into a `LineWatcher` before alacritty parses it, but only when the session has watch patterns. `LineWatcher` recognises OSC strings only to skip them.
- `vte` 0.15 passes OSC 7501, 9, 99, 777, 133, 7 and 3008 to `unhandled`, so none reaches the app.
- Focus reports are never sent, although alacritty tracks mode 1004 (`TermMode::FOCUS_IN_OUT`).
- `ShellSpec.program` *replaces* the shell. A login shell is used only when `program` is unset and `args` is empty (`spawn_with_id`).
- alacritty's `tty::Options.env` can only add variables. The child inherits Scryne's whole environment (alacritty_terminal 0.26 `tty/unix.rs`).

### Launching agents (Phase 0)

**Run agent profiles inside the owner's shell**, not as the PTY child. With `program: "claude"` as the child, there is no shell to return to when Claude exits, no OSC 3008 from the shell, and, when Scryne starts from the GNOME launcher, possibly no PATH entries from `~/.bashrc`, where `claude` and `codex` often live [unverified].

Proposal: spawn `$SHELL -l -i`, wait for the first prompt (OSC 3008 `type=shell` is the readiness signal), then write the profile's `command` line to the PTY. If that proves fragile, use `$SHELL -l -i -c '<cmd>; exec $SHELL -l -i'`. Profiles keep `program` for things that should replace the shell, such as a tunnel script.

**Environment:**

- Add `SCRYNE_SESSION_ID=<uuid>`, `TERM_PROGRAM_VERSION` and `SCRYNE_PROTOCOL=1` through `tty::Options.env`.
- Removal cannot go through alacritty, so scrub Scryne's own environment first thing in `main`, before any thread starts (`std::env::remove_var` is `unsafe` in edition 2024, which the crate uses [read]).
- Scrub only when Scryne was started with `CLAUDECODE` set, that is, from a Claude Code terminal. Strip a named list, never a wildcard, which would also strip settings the owner sets on purpose. Minimum: `CLAUDECODE`, `CLAUDE_CODE_ENTRYPOINT`, `CLAUDE_CODE_DISABLE_TERMINAL_TITLE` (the last turns off Claude's status reporting [ran]). A Claude Code session here exports about 30 `CLAUDE_*` names, including its own session id [ran: `env`]; which of these affect a child Claude is [unverified], so Phase 0 checks and extends the list.
- Never fake `TERM_PROGRAM=ghostty` (as cmux does) or `VTE_VERSION`.

**Shift+Enter** sends CR today [read: `keys.rs`], so multi-line prompts do not work. Add a per-profile `shift_enter` byte sequence, defaulting to `ESC CR`, which many TUIs read as Alt+Enter [unverified]. Zed sends LF [read in research]. Phase 0 tests both with Claude and Codex.

### Layer 1: in-band (Phase 1a, no setup)

1. **Always-on OSC capture.** Split `LineWatcher` into an always-present escape scanner, which buffers OSC payloads up to 4 KiB across read boundaries, and the optional line matcher. Payloads go to a new `sessions/osc.rs`.
2. **Answer the 7501 query.** On `7501;?`, send `ESC ] 7501 ; ? ESC \` as `Msg::Input` through the same `EventLoopSender` alacritty uses for its own replies. `WatchReader` needs a clone of `pty_slot`.
   - **Ordering, checked by reading** [read: alacritty `event_loop.rs`; prototype `sessions/terminal.rs`]: `pty_slot` is set before `event_loop.spawn()`. The loop calls `pty.reader().read()` before `parser.advance()`. The DA1 reply to the following `CSI c` is produced inside `advance` and goes through the same channel, and `drain_recv_channel` writes `Msg::Input` in FIFO order. So a reply queued inside `read()` is written before the DA1 reply.
   - Claude Code reports status only when this reply beats DA1 [ran]. **Not yet run inside Scryne**; it is the first Phase 1a check.
3. **Parse 7501 reports:** `key=value` pairs separated by `:`. `state` required; `app` at most 32 bytes; `msg` and `title` base64. Discard the whole report on any violation or on control characters in decoded text. At most 256 records per session, keyed by `id`; show the most urgent (blocked > error > done > working > idle).
4. **OSC 9 / 777 / 99** become notifications. Exclude ConEmu `9;<digit>;` forms; `9;4` is progress. Reserve the OSC 777 title `scryne` for structured JSON from Scryne's hooks.
5. **OSC 3008.** Ubuntu 26.04's `/etc/profile.d/80-systemd-osc-context.sh` makes bash emit, on every prompt and command, `3008;start=<id>;type=shell|command;…;cwd=<PWD>` and `3008;end=<id>;exit=…;status=N[;signal=SIGx]` [read the script; ran a login shell in review]. This gives the live cwd, command start and end with exit status, and the "agent returned to the shell" signal, with no setup and no `/proc`.
6. **OSC 7 and 133** are parsed for other systems. On this machine they do not fire: Ubuntu's `vte-2.91.sh` emits them only when `VTE_VERSION` is set [ran in review]. Fallback for cwd: `tcgetpgrp` plus `/proc/<pid>/cwd` (Phase 2).
7. **Focus reports.** When mode 1004 is set, write `CSI I` / `CSI O` on panel focus changes and window activation. Claude Code and Codex both enable it [ran]; Codex's default notification condition, `unfocused`, depends on it [docs].
8. **In-band reports are display only.** Anything printed to the PTY can forge them (`cat` of a hostile file). No button ever writes to the PTY because of a report; there is no Approve button. Strip control characters, cap `msg` at 200 characters, and attribute reports to the session, not to a named agent.

**Coverage with no setup:**

- Claude Code 2.1.295 or newer [docs]. 2.1.314 is installed, and its handshake was observed [ran]. **Its `working`, `blocked` and `done` reports have not been observed**, because no prompt was submitted. Before Phase 1a, spend one cheap prompt in the existing `ptyprobe.py` that triggers a permission request, record what Claude emits, and plan 1a from that. If `blocked` does not arrive, the most important state waits for hooks.
- Codex releases with `terminal_program_status.rs` (commits 2026-10-09 to 10-28; v0.166.0 is likely the first release [unverified]). **The installed 0.147.0 predates it** [ran]. Upgrade Codex rather than relying on BEL.
- The PTY is the transport, so this also works over SSH and in containers.
- **Not inside tmux.** Claude Code inside tmux asks tmux, not the outer terminal [docs]. If the owner adopts tmux, for example to keep agents alive (question 3), OSC 7501 and `terminalSequence` stop reaching Scryne; only the socket would still work.

### Layer 2: `scryne` CLI, socket and hooks (Phase 3)

```text
scryne status <idle|working|blocked|done|error|clear> [--kind permission|question|auth] [--app N] [--msg T]
scryne notify --title T --body B
scryne hook <claude|codex|codex-notify|copilot|auto>   # reads hook JSON on stdin; exits 0
```

**Output rule.** `scryne hook` prints nothing, except that for Claude it may print one JSON object whose only key is `terminalSequence`. Anything else on stdout could be read by the agent as a decision.

**Transport order.** For Claude: the socket, then `terminalSequence` (Claude writes it through its own output path [docs]), then `/dev/tty`. For other agents: the socket, then `/dev/tty`, labelled best effort, because a hook writing to `/dev/tty` can land inside the TUI's own escape sequences [unverified]. Otherwise exit 0 silently.

**Socket:** `$XDG_RUNTIME_DIR/scryne/<instance>.sock`, directory 0700, socket 0600; peer uid checked with `SO_PEERCRED`; per-session token; newline-delimited JSON, at most 16 KiB. **Ingest only:** no send, screen-read or run methods. Ingestion must not become an execution channel ([open questions](open-questions.md)).

**Installing hooks** (question 6): never silent. "Install integration" shows the diff of the agent's settings file and asks first. One action removes it and restores the file byte for byte. Install at user level only: Copilot also reads a repository's `.claude/settings.json` [docs], so repository content could bring hooks with it. Hooks add the tool name on a permission request and the last assistant message.

### Snippets (offered by the installer in Phase 3)

Every command is guarded, so it does nothing outside Scryne. **Claude Code, `~/.claude/settings.json`** (merged into an existing `hooks` object):

```json
{
  "hooks": {
    "SessionStart":      [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "UserPromptSubmit":  [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "PermissionRequest": [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "PostToolUse":       [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "Notification":      [{ "matcher": "permission_prompt|elicitation_dialog|agent_needs_input",
                            "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "Stop":              [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "StopFailure":       [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "SessionEnd":        [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }]
  }
}
```

| Claude Code event | Scryne state |
| --- | --- |
| `SessionStart` | idle; records `session_id` and `transcript_path` |
| `UserPromptSubmit`, `PostToolUse` | working |
| `PermissionRequest` | needs-permission with the tool name. Fires at once [docs] |
| `Notification` `permission_prompt` | needs-permission. Arrives about 6 s after the prompt [docs] |
| `Notification` `elicitation_dialog`, `agent_needs_input` | needs-input |
| `Stop` | done; stays working if `background_tasks` is non-empty |
| `StopFailure` | error |
| `SessionEnd` | clear |

**Codex, `~/.codex/config.toml`**, needed only on versions without 7501:

```toml
notify = ["sh", "-c", "[ -n \"$SCRYNE_SESSION_ID\" ] && exec scryne hook codex-notify \"$1\" || true", "scryne-notify"]

[tui]
notifications = ["agent-turn-complete", "approval-requested", "async-question"]
notification_method = "osc9"          # "auto" picks BEL in a terminal it does not recognise
notification_condition = "unfocused"  # works once Scryne sends focus reports (Phase 1a)
```

**Codex hooks, `~/.codex/hooks.json`.** Same file shape and guarded command as Claude's, with `scryne hook codex`, but different events [docs]: `SessionStart`, `UserPromptSubmit`, `PermissionRequest`, `PostToolUse`, `Stop`, `Interrupt` and `SessionEnd`. Codex has no `Notification` or `StopFailure`. `SessionEnd` and `Interrupt` time out at 1 s (maximum 3 s), so give them `"timeout": 1`. Codex asks the owner to trust changed hooks once.

Snippets for opencode, pi, Copilot and Antigravity are left out: their payload shapes are [unverified].

### Resuming conversations (Phase 2, no hooks)

`claude --session-id <uuid>` starts a conversation with a given id, and `claude --resume <id>` reopens it [ran: `claude --help`, 2.1.314]. `codex resume --last` picks the most recent session in the cwd [ran: `codex resume --help`, 0.147.0].

Scryne launches Claude as `claude --session-id <session uuid>` and restores it with `claude --resume <session uuid>`. Codex restores with `codex resume --last`; two Codex sessions in one directory could swap [unverified], until Phase 3 hooks record the exact id. Profiles opt in with `restore: "resume"`; the default is `"shell"`.

## 4. Git review monitor

### Discovery

- Walk breadth-first from each root using `d_type` only, no symlinks, maximum depth 6. Skip dot-directories and heavy names: `node_modules target build dist out vendor venv .venv __pycache__ .gradle .m2 .cache .idea bazel-out Pods DerivedData`.
- **Stop at a valid `.git`:** a directory containing `HEAD`, or a file starting with `gitdir:`. On this machine `~/src/.git` is an empty directory and Git says `~/src` is not a repository; without the check the walk found nothing [ran]. Always descend into the root itself.
- **Budget:** 20,000 directories or 2 s. Past either, stop and name the heavy plain subtree so the owner can exclude it.
- **Cost** [measured]: on the 200-repo fixture, stopping at `.git` read 819 directories in 2.0 ms on one thread; a full walk read 12,729 in 100 ms. On the real `~/src` (ext4/NVMe), the validated stop walk took 0.26 ms; a partly cold full walk took 2.3 s for 23,795 directories.
- **Re-run the walk on every full sweep** (every 60 s while focused). It needs no watches, so a new clone in `~/src/team-a/new-svc` appears within a minute.
- **Repositories the walk cannot reach** (the full walk of `~/src` found five nested clones in ignored directories [ran]) come from `git worktree list --porcelain` per repository (3 ms; finds `.claude/worktrees/agent-x`), open files, directories the Explorer expands, and session cwds. The registry persists in `$XDG_STATE_HOME/scryne/repos.json`.

### Status

```text
git --no-optional-locks status --porcelain=v2 --branch --show-stash -z --untracked-files=normal
```

Run with `LC_ALL=C GIT_TERMINAL_PROMPT=0`. Use `-uall` only for an untracked directory the owner expands.

[measured] 202 repos with a pool of 8: 49 ms wall; p50 1.7 ms, p95 2.5 ms, max 20 ms (a 25k-file repo); about 0.4 s CPU, mostly fork/exec. `-uall` produced 612 KB against 25 KB for `-unormal`. The slow path is a stale index stat cache: two real repos took 315 ms and 118 ms, and 1.3 ms and 1.7 ms after one ordinary `git status` refreshed the index.

- Pool of `min(8, cores)`; at most one status in flight per repository, with generation counters, as the Explorer already does [read: `GitState`]. 10 s timeout, then "slow". Entries capped at 10,000.
- Not used: gitoxide 0.90 (no faster on one thread, slower pooled [measured]); Git's fsmonitor (not supported on Linux in git 2.53 [ran]).

### Refresh triggers

Each trigger is debounced 300 ms per repository. The base is polling, not inotify.

| Trigger | Notes |
| --- | --- |
| **Fingerprint poll, every 5 s:** stat `index HEAD FETCH_HEAD packed-refs MERGE_HEAD rebase-merge rebase-apply CHERRY_PICK_HEAD REVERT_HEAD BISECT_LOG` in each Git directory | About 2,000 stats for 202 repos; the 8-name version took 2.5–3.1 ms [measured]. Catches commit, add, checkout, stash and fetch. No inotify watches. **Misses push**, which changes only `refs/remotes/**` [measured] |
| A session in the repository produced output, then was quiet for 2 s | Catches a push from a Scryne terminal, and agent edits |
| **Any agent changes to done, needs-* or error** | A **full** sweep, at most one per 10 s. Agents often edit sibling repositories, not just their cwd ([open questions](open-questions.md)). About 50 ms wall per sweep warm [measured] |
| A document is saved or reloaded from disk | Refreshes its repository |
| Explorer watcher events in listed directories | Exist today [read: `panels/explorer/watch.rs`] |
| Full sweep: startup; window regains focus (repos not refreshed in 60 s); every 60 s focused; every 5 min unfocused | Catches edits made outside Scryne. Also re-runs discovery |
| inotify on Git metadata (later, only if 5 s latency annoys) | 995 watches for 202 repos [measured]. Budget min(8,000, 15% of `max_user_watches`). This machine already uses about 17.7k of 65,536, mostly VS Code [measured] |

Watching worktrees is ruled out: 12k–15k watches on the fixture [measured], an extrapolated 376k for 200 real repositories [unverified].

### Index refresh

**Off by default, with a one-click action** [proposal]. A repository whose read-only status takes over 100 ms twice shows "status slow (315 ms)" and a **Refresh index** button that runs `git update-index -q --refresh`. That writes only stat data, as the owner's own `git status` does, but it can briefly hold `index.lock` while an agent runs Git in the same repository, and the agent's command would fail. `git.refresh_index: "auto"` enables the research's rule: no `index.lock`, no output from a session in the repository for 30 s, 2 s since the last event. Ignore the `index` event the refresh causes.

### What counts as "to review"

| State | Listed | Badge |
| --- | --- | --- |
| Conflict (`u` entries), or merge, rebase, cherry-pick, revert or bisect in progress (stat in the Git directory) | yes, and also in **Needs you** | red `CONFLICT` / `REBASING` |
| Staged changes | yes | `+3` |
| Unstaged modified, deleted or type-changed; dirty submodule | yes | `~5` |
| Untracked (a collapsed directory counts as one) | yes, counted separately; mutable per repository | `?2` |
| Ahead of upstream; or no upstream and commits on no remote (`rev-list --count HEAD --not --remotes`, 1 ms) | yes | `↑2` / `↑3 local` |
| Repository with **no remote at all** | no; the unpushed check is skipped (one config read) | none |
| Behind only; stash only; detached HEAD with nothing unique | no; "Show all" shows them | `↓1`, `stash 2` |
| Clean | no; counted in the footer | — |

Without the no-remote rule, `--not --remotes` excludes nothing in a local-only repository, and every personal or experiment repository would show `↑N local` forever [unverified: from Git semantics].

### Rows

```text
⚠ svc-orders   feat/retry ↑2   +1 ~3 ?1   ◐ claude  ● codex   4m   (slow)
```

- Path relative to its root; branch or `detached @abc1234`; ahead and behind; counts; any operation in progress. Linked worktrees are listed under their main repository.
- **Agent badges:** one per session whose cwd is inside the repository, with its status glyph. Clicking focuses the terminal.
- **Last change:** the latest of the `.git/index` and `HEAD` mtimes, the last trigger, and the last status change. Never scans the worktree.
- **"New" dot:** the snapshot differs from when the owner last expanded the row. The snapshot is the porcelain output (minus `branch.ab`) plus `(size, mtime_ns)` of every dirty path. Porcelain v2 lines carry no worktree content, so an agent editing a file that is already ` M` leaves the line unchanged [unverified: from the format]. The extra `lstat` calls are at most a few hundred.

**Expanding a row** shows files straight from the held status output; no Git command runs. Each file shows XY status, both paths for a rename, `(open)` if a panel has it, and ✓ once viewed (Phase 3). `+/−` counts come from `git diff --numstat` (10 ms on the 25k-file repo [measured]), run once on expand.

**Commits to review.** A repository that is only ahead has a clean worktree, so its file list is empty. At home agents commit on branches ([brainstorm](brainstorm.md)), so this is the main home case. When a row is ahead or has local-only commits, expanding it also runs `git log --oneline --no-decorate @{u}..HEAD` (or `HEAD --not --remotes`) and `git diff --name-status <base>...HEAD`. Those files open with a `Range` diff target [proposal; about 0.5 day, estimate].

**Opening a file.** Enter opens the file, or focuses the panel that has it, in **Diff** mode:

| Target | Command | When |
| --- | --- | --- |
| Head (default) | `git diff HEAD -- path` | always; today's only mode [read: `panels/file/git.rs::diff_file`], which the owner has used |
| Staged / Unstaged | `git diff --cached -- path` / `git diff -- path` | a switch shown only when the file has both |
| Range | `git diff <base>...HEAD -- path` | from the commits list |
| Untracked | `--no-index /dev/null` | exists |

A file deleted in the worktree has nothing for `FilePanel::open` to open. It opens as a diff-only view built from `git diff HEAD -- path`. One diff takes 4–8 ms on the 25k-file repository [measured].

**Actions** on a repository: new session here, terminal here, reveal in Explorer, refresh, mute untracked, hide. **No stage, commit, discard or push in the MVP.** The owner commits in a terminal. Scryne never runs a Git write by itself, except the opt-in index refresh.

### When a review is done

**Git decides:** a repository leaves the list when Git reports nothing to review. **Viewed marks (Phase 3)** track progress; they are not approval. Each stores a fingerprint per (repository, path): XY, index OID, worktree size and mtime (plus a content hash when those match). A file is marked viewed after its Diff has had focus for 1 s, or by `v`. If the fingerprint changes, the mark drops and the row gets the "new" dot. Stored in `$XDG_STATE_HOME/scryne/review.json`.

### Changed open files

`Documents::check_disk` polls open files once a second, reloads clean buffers and raises a conflict for dirty ones [read: `documents.rs`]. Phase 2 adds:

- `external_change_seq` and `seen_seq` on each document;
- a **Changed files** row per document reloaded while unseen, with "+N −M since you looked", computed in memory from the buffer before and after reload (not a diff against HEAD);
- a red **Needs you** row for a dirty buffer with a disk change, or a file deleted on disk.

Scryne never says "the AI changed this" unless a hook supplies the path.

**Turn scope (Phase 3).** When a session goes from working to done, compare two snapshots of its repository, including the dirty-path fingerprints above. The Done row then shows "changed 3 files in svc-orders", expandable. This is the cheap version of Antigravity's "N files changed" cards [docs].

## 5. Panel and tab indicators

Every tab has two slots. The left slot also carries the kind icon. Each condition has its own shape and colour, so colour-blind users can tell them apart.

| Condition | Applies to | Left slot | Title | Clears when |
| --- | --- | --- | --- | --- |
| Needs you | needs-permission (lock), needs-input (`?`), needs-auth (key); document conflict or deleted (`!`) | amber filled circle with glyph | normal | the state changes, never on focus |
| Error | error; abnormal exit | red ✕ circle while unread, red outline once read | normal | unread on focus; glyph on next `working` or restart |
| Done / changed (unread) | done-unread; exited-0-unread; document changed on disk; BEL; new output in a hidden `unknown` terminal | green check (sessions) or blue dot (documents, output) | **semibold** | 1 s of focus, or typing |
| Working | working | small static grey ring; reported progress as a thin underline | normal | the state changes |
| Exited (read) | exited and seen | grey square | dimmed | restart or close |
| Unsaved | dirty document | **right slot:** a dot that becomes × on hover | normal | save |

- **Static glyphs, no animation.** Thirty animated tabs would repaint continuously.
- **No Git letter in the tab.** The Diff switch already appears only when a diff exists, the Explorer shows letters, and the Inbox lists repositories.
- **Roll-ups:** the overflow chevron shows the highest-priority hidden glyph and a count; collapsed areas show amber and green counts.
- **Implementation:** one helper, `workspace/badges.rs`, maps an `Indicator` to an element. Today the glyph is drawn twice: `skin.rs::tab_row_element` tints the kind icon with `theme.warning`, and `TerminalPanel` draws its own dot [read]. Both move to the helper; file panels use it too.

## 6. Layout and default arrangement

`Workspace::build_default_layout` builds a fixture-shaped layout today: `agent`, `shell`, `tunnel` and `logs` shells plus `README.md`, with the Explorer alone on the left [read]. Proposed default:

```text
┌ title bar:  ▲2  ✓3   Scryne (2)                                                          ┐
├───────────────┬─────────────────────────────────────────────────────────┬───────────────┤
│ INBOX  (55%)  │ center: agents   claude·svc ▲ | codex·dto ◌             │ right dock:   │
│  Needs you    │ ─────────────────────────────────────────────────────── │ empty, closed │
│  Done         │ center: work     spec.md • | Retry.java (diff)          │               │
│  Repos (7)    │                                                         │               │
├───────────────┤                                                         │               │
│ EXPLORER      │                                                         │               │
├───────────────┴──────────── bottom: Utilities (collapsible) ──────────────┴───────────────┤
│ shell | tunnel ▲                                                                          │
├ status bar: focused session status · source · repo/branch ────────────────────────────────┤
```

- **Fixed:** the title bar and the status bar. Everything else can move.
- **Left dock:** 340 px (section 2), the Inbox above the Explorer. Edge docks hold a full split tree; gpui-kit has no top dock and no floating windows [read].
- **Singletons:** the Inbox and the Explorer (keys in section 1). Opening one again focuses it; when closed, its shortcut reopens it in the default place. Positions persist.
- **New panels:** an agent session goes to the center group that last held a focused agent; a utility profile to the bottom area; a file to the last focused center group (exists). Profiles can override with `area`. A jump always focuses the existing panel and reveals its area.

### The Explorer

**It stays on the left by default**, where the owner is used to it. The owner does not need to move it.

**Dragging rule** [read: gpui-base 0.8.1 `dock/tab_group.rs`]: a group is draggable when `!is_locked && !is_last_panel`, and `is_last_panel` means the group is alone in its container with at most one visible panel. So in today's layout the Explorer, alone in the left dock, **cannot be dragged out**. In the proposed layout it shares the left dock with the Inbox and **becomes draggable**.

If it is moved, the shortcuts must follow. Today `area_name` maps `DockPlacement::Left` to "Explorer", and `on_toggle_explorer` always toggles the left dock [read: `workspace/mod.rs`], so after a move Ctrl+Shift+B would hide the Inbox. Phase 0 fix: `ToggleExplorer` finds the area holding the Explorer and reveals and focuses it, or collapses that area; area names become positional (Left, Right, Bottom, Main).

### The owner's three complaints are fixed in `d3086e9` [read]

- **Close button:** one-panel groups use `PanelStyle::TabBar`, so the tab and its × always show.
- **Scrollbars:** `ScrollbarMode::Always`, with a stronger thumb.
- **Diff:** the Diff mode tab appears only when `git diff` finds changes; the diff runs on open, save, reload and activation.

The automated trial still passes 61 of 64 checks, with the same three expected failures. The owner has not yet tried the fixes in a real window.

## 7. Markdown editing

### Where things stand

[decisions](decisions.md) records editable rendered Markdown as central, and also that the owner accepted source plus rendered preview to trial GPUI. The [brainstorm](brainstorm.md) says adding a `> Decision:` comment "must not require a side-by-side preview or switching out of a read-only preview mode". This document proposes a path; question 1 asks the owner whether it is enough.

### Candidates

From the owner's pasted Google AI answer, each claim checked in the Markdown research:

| Candidate | Verified facts | Verdict |
| --- | --- | --- |
| `gpui-kit-markdown-editor` 0.1.1 | Exists (Apache-2.0); builds on `editor_host` [read]. Pins `gpui-pre =0.3.9`, so **does not resolve with gpui-kit 0.8.1** [ran]. Serializer rewrites to canonical Markdown; `set_source` clears undo [read] | Reference only |
| Markion | MIT; source-backed Visual Edit, byte-faithful by design [read]. On gpui 0.2.2, so a **second GPUI** in the graph [ran] | Reference only; the best written specification |
| Velotype | Apache-2.0; binary only; pins `=0.3.9`; canonical serializer [read] | Avoid |
| "gpui-kit's own WYSIWYG editor" | **False.** Block-editor PRs #3049 and #3566 closed unmerged; 0.8.1 has only the source `Editor` | — |
| zorite-editor 0.11.3 | MIT; resolves with gpui-kit 0.8.1 to one gpui-pre 0.3.10 [ran]. Live preview over a raw `String`. Obsidian-flavoured scanner, `$$` normalisation, table comment lines, needs CRLF handling [read] | Optional 1–2 day spike, later |

No candidate has been compiled. The `cargo check` runs were stopped by the /tmp quota and then by the permission policy [ran].

### The owner's tip: range decorations

The owner suggested using the editor's range decorations for Markdown styling. The API exists [read: gpui-base 0.8.1 `input/editor/decorations.rs`, via review]. `create_decorations_collection` takes GPUI `HighlightStyle`s (colour, weight, style, background, underline, strikethrough, `fade_out`) over ranges that follow edits and are not part of undo. `create_range_decorations_collection` draws `Fill` or `Frame` backgrounds. `EditorState` is `InputBaseState<EditorMode>`, so the prototype's buffer has both. Limits: no font size, and decorations do not affect layout, so headings cannot grow and markers can only be faded, not hidden.

**Styled source mode** [proposal; 1–2 days, estimate]: bold and italic spans; headings bold in the accent colour; syntax markers faded; `> Decision:` blocks with a `Fill` background; code spans tinted. It is byte-faithful by construction and keeps one rope, one undo and the existing conflict handling. Tables and images stay the Preview's job, but Source becomes much closer to what the owner wants.

### Path

| When | What |
| --- | --- |
| Now (Phases 0–1) | Keep Source (`EditorState`) and Preview (`TextView`, 150 ms debounce) [read: `panels/file.rs`, `panels/file/preview.rs`]. One rope is the only source of truth; dirty and conflict state live in `Documents` |
| Phase 2 (1–1.5 days, estimate) | **"Add `> Decision:` below"** on a hovered block in Preview opens a small **inline input in the preview**. On Enter it inserts `\n> Decision: <text>\n` at the end of the block's span as a range insert. It never jumps to Source. Task checkboxes toggle `[ ]` / `[x]` the same way. Blocks come from `editor_host::parse_markdown` with `BlockNode::span()` |
| Phase 3 (1–2 days) | Styled source mode, above. Double-click in Preview jumps to Source at that position |
| Later (3–6 weeks) | A Scryne-owned block-swap editor on `editor_host`: the block under the caret shows its source, the rest are rendered. One rope, one undo. Markion's contract is the specification |

Every edit is a range replacement in the existing rope, so untouched bytes never change. The micro-edit pattern comes from Zed's preview; copy the idea, not the code (GPL).

**Dependency rule.** Keep Markdown editing code inside Scryne, or vendor a crate at a commit known to compile with the pinned gpui-kit. A `^0.3` requirement is not enough: gpui-pre 0.3.9 → 0.3.10 changed `KeyBinding::new` to take `&'static str` and `Modifiers::secondary` to take `cx` [read in research], so a crate can resolve and still not compile.

## 8. Zed crates and licensing

**Facts** [read in research]:

- At Zed 08cbb88, every Zed crate above GPUI that Scryne would want is **GPL-3.0-or-later**. GPUI and its plumbing are Apache-2.0.
- `gpui-pre` 0.3.10 is Zed's GPUI source at 08cbb88. One file differs in `gpui` (`action.rs`), and the wgpu backend is adapted to crates.io wgpu 30.0.1.
- Every crate with `editor`, `project` or `workspace` in its closure pulls in 90–112 Zed crates. Only `git`, `terminal` and `fs` are realistic as libraries.
- Mixing Zed crates with gpui-kit needs shim crates. Resolution was verified; compilation was not. A plain Cargo `[patch]` that renames the package silently does nothing [ran].
- Linking any GPL crate makes the distributed binary GPL-3.0. Porting Zed code into Scryne files makes those files GPL derivatives, and removing the dependency later does not undo that. This is the standard reading of GPL-3.0, not legal advice.

**The owner's position** is open: Zed crates may be fine "especially at first", but closed source may matter later.

**Recommendation: no Zed crates in the MVP.** Nothing in Phases 0–3 needs them. Every planned feature is in Apache-2.0 crates already or is small application code. This keeps the closed-source option open at no cost now. Question 7 asks the owner to confirm.

**Keep these swappable**, so a GPL phase could be entered or left cleanly:

- **Git behind a trait,** `repos::Backend` (`status`, `diff`, `worktrees`), on the Git CLI. Zed's `git` crate (22 internal crates, also drives the CLI) is the only realistic candidate. If used, it goes behind a `zed-git` cargo feature, never into core code.
- **Terminal features on Apache-2.0 `alacritty_terminal`**, with Zed's code as specification only: `file:line` links (`RegexIter`, `Cell::hyperlink` for OSC 8), scrollback search (`RegexSearch`), foreground process and cwd tracking.
- **Rule for contributors and agents:** read Zed for ideas; never paste or adapt its code into Scryne files.

## 9. Configuration

The owner is "good with declarative json config". **Recommendation: JSONC now**, deserialized into typed Rust structs with `#[serde(deny_unknown_fields)]` and defaults. Minimal in Phase 0, full in Phase 3.

**gpui-shell is not a configuration system** [read in research]. It is a QuickJS runtime for script-built *panels*, at milestone M0 ("not a stable interface"). Its default `webview` feature switches the whole app to GPUI Fast, so it would need `default-features = false`. The closest match to wezterm-style "configuration as code" is Lua through `mlua`, returning the same config struct.

- **Files:** `~/.config/scryne/settings.jsonc`; in Phase 3, an optional per-repository `.scryne/settings.jsonc`.
- **Parser:** `serde_json_lenient` 0.2.4 (Zed's choice) is in the local registry; `jsonc-parser` is not. Pick one in Phase 0.
- **Schema:** `schemars` 1.2.3 generates it through `scryne schema`. `deny_unknown_fields` would reject the `"$schema"` key, so the root struct gets `#[serde(rename = "$schema", default)] schema: Option<String>`, and a test parses the shipped example.
- **Paths:** `~` and `$VAR` are expanded on load; `Command` does not expand them.
- **Live reload (Phase 3):** `notify` 8.2.1 (already a dependency), 100 ms debounce. A bad save keeps the last good config and adds a Needs-you row that points at the line.
- **App-written state is separate:** `layout.json`, `repos.json`, `review.json` under `$XDG_STATE_HOME/scryne/`. The app never rewrites config. Dragging changes layout state only.

**Example:**

```jsonc
{
  "$schema": "./settings.schema.json",
  "version": 1,
  "roots": ["~/src"],
  "discovery": { "max_depth": 6, "exclude": ["~/src/scratch"], "dir_budget": 20000 },
  "profiles": {
    // "command" is typed into the login shell; "program" replaces the shell.
    "claude": { "command": "claude", "agent": true, "area": "center", "restore": "resume" },
    "codex":  { "command": "codex",  "agent": true, "restore": "resume" },
    "shell":  { "area": "bottom" },
    "tunnel": { "program": "~/bin/tunnel.sh", "area": "bottom", "monitor": true,
                "watch": [ { "pattern": "[Pp]assword:", "state": "needs-auth" } ] }
  },
  "terminal": { "shift_enter": "\u001b\r" },
  "scrub_parent_agent_env": ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_DISABLE_TERMINAL_TITLE"],
  "attention": { "mark_read_on": "focus", "read_delay_ms": 1000, "dedupe_seconds": 30,
                 "desktop": ["needs", "error"], "sound": null },
  "inbox": { "fold_shells_above": 8 },
  "git": { "pool": 8, "untracked": "normal", "review_unpushed": true,
           "sweep_seconds": { "focused": 60, "unfocused": 300 },
           "refresh_index": "manual", "muted_untracked": [], "hidden_repos": [] },
  "keys": { "attention.next": "ctrl-shift-a", "attention.back": "ctrl-shift-alt-a", "inbox.focus": "ctrl-shift-i" },
  "hooks": { "attention": ["notify-send", "{title}"] }   // Phase 3: external command, JSON event on stdin
}
```

Profiles map onto the existing `ShellSpec` (`program`, `args`, `cwd`, `env`, `watch`) [read], adding `command`, `agent`, `monitor`, typed watch targets, `area`, `restore` and `shift_enter` (which overrides the `terminal` default).

**Later, configuration as code**, only if declarative config proves too limiting: external-command hooks first (Phase 3, any language); then Lua through `mlua`, where `scryne.lua` returns the same `ScryneConfig` plus `scryne.on("attention", fn)`; gpui-shell only for user-written panels, after it leaves M0.

## 10. MVP plan

**Working rules:** stay on gpui-kit =0.8.1 and add no Zed crates. Every phase ends with `cargo test --lib` passing, the headless `trial` passing (61/64 today, three expected failures), and the owner using the build for real work. Days are agent-assisted working days [estimate].

| Phase | Days | The owner can then |
| --- | --- | --- |
| 0 | 1.5–2 | Open `~/src`, run Claude and Codex in tabs, edit and preview files, review diffs, close tabs with × |
| 1a | about 2 | See on every tab whether it needs them, finished or failed; jump to the next one; get a desktop notification while elsewhere |
| 1b | about 2 | See every agent and everything that needs them in one Inbox |
| 1c | about 2 | Jump back, keep a second filtered Inbox, mute noisy sessions |
| 2 | 5–6 | See which of ~200 repos need review, read diffs and agent commits, resume Claude conversations after a restart, add `> Decision:` from the preview |
| 3 | pick items | Fix daily pain one item at a time |
| 4 | when asked | Filter by project |

### Phase 0: run it on real work (1.5–2 days)

| Task | Files |
| --- | --- |
| Rename the crate and binary to `scryne`; update the "throwaway" wording. Tag `gpui-trial-final` first. **Leave the directory where it is** until after Phase 1, so trial doc paths stay valid | `Cargo.toml`, `src/lib.rs`, README |
| Minimal `config.rs`: roots, profiles, `$schema` field, path expansion, read once at startup. Command-line root optional | new `src/config.rs`; `src/main.rs` |
| Layout at `$XDG_STATE_HOME/scryne/layout.json` (still honour `$SCRYNE_LAYOUT`); layout file not keyed by one root; Explorer keyed `explorer` with roots as top-level nodes | `src/workspace/layout.rs`; `src/panels/explorer/mod.rs` |
| Default layout from section 6; Inbox slot shows a placeholder until 1b | `src/workspace/mod.rs::build_default_layout` |
| `ToggleExplorer` follows the Explorer; positional area names | `src/workspace/mod.rs` (`area_name`, `on_toggle_explorer`); `src/workspace/chrome.rs` |
| Session UUIDs, persisted, as `SCRYNE_SESSION_ID`; agent profiles run inside `$SHELL -l -i` (`command` vs `program`) | `src/sessions/terminal.rs`; `src/workspace/layout.rs` |
| Environment scrub at the top of `main`; per-profile `shift_enter` | `src/main.rs`; `src/panels/terminal/keys.rs` |
| Enable tree-sitter for the owner's languages (Java, TypeScript, Python, YAML and others gpui-kit offers; it has no JSON grammar [read in review]). Measure build time | `Cargo.toml` |
| Quit prompt lists running sessions too; today it lists only dirty documents | `src/workspace/mod.rs::ask_before_quitting` |
| Probe: one Claude prompt that triggers a permission request in `ptyprobe.py`; record the 7501 reports | scratch, not shipped |

**Acceptance:**

- [ ] `scryne` opens `~/src` with no fixture. The inotify watch count in `/proc/<pid>/fdinfo` equals the number of listed directories.
- [ ] Claude Code and Codex run for an hour of real work: paste, multi-line paste, Shift+Enter, Ctrl+C, mouse, resize. With Scryne started from the GNOME launcher, `claude` is found on PATH, and exiting it leaves a live shell in the tab.
- [ ] After dragging the Explorer to the right dock, Ctrl+Shift+B toggles the right dock and the Inbox stays visible. It survives a restart, and Reset layout puts it back on the left.
- [ ] Every new chord works on the owner's GNOME session and inside a terminal panel.

### Phase 1a: signal (about 2 days)

| Task | Files |
| --- | --- |
| Always-on escape scanner split from `LineWatcher`; `WatchReader` gets `pty_slot`; `SessionEvent::Status`, typed-input event, last-output time, cwd from 3008 | `src/sessions/terminal.rs` |
| 7501 reply and parser; OSC 3008; OSC 9/777/99/133/7; unit tests for split reads, invalid reports, dedupe and stale | new `src/sessions/osc.rs` |
| Status model: `SessionStatus { state, kind, source, app, detail, since }`, precedence, dedupe, stale, `idle` after `working` as done | new `src/attention/status.rs` |
| `attention.rs` becomes a view over session status and document flags, with unread marks (`change_seq`/`seen_seq`). Keep `raise` for patterns | `src/attention.rs` → `src/attention/` |
| Stop focus from clearing needs-*; 1 s focus-to-read timer; focus reports | `src/panels/terminal/mod.rs` |
| Tab indicator helper | new `src/workspace/badges.rs`; `skin.rs`; `panels/terminal/mod.rs` |
| Title-bar counts, window title, status-bar source, hidden-area counts; Next attention in the new order | `src/workspace/chrome.rs`; `src/workspace/mod.rs` |
| Desktop notifications through GPUI, only while unfocused | new `src/notify.rs` |

**Acceptance:**

- [ ] **Handshake.** `claude` reaches `idle` with source OSC 7501 within 2 s, with no hooks. This proves the reply beats DA1.
- [ ] **Transitions.** Submit a prompt: `working`. Switch away and let it finish: the tab gets a check and the green count rises. Focus it for 1 s: read. Type: `idle`.
- [ ] **Permission.** As the Phase 0 probe found. If Claude sends `blocked`, the tab shows needs-permission within 1 s, focusing does not clear it, approving does. If not, record it and move hooks earlier.
- [ ] **Codex** (a 7501 release): the same transitions with no configuration.
- [ ] **Shell return.** Quit Claude: the session goes back to `unknown`, not `exited`.
- [ ] **Tunnel pattern.** `Password:` shows `needs-auth (pattern)` until Enter is typed.
- [ ] **Desktop.** With Scryne unfocused, a blocked agent raises one notification; three within 10 s merge into one.

### Phase 1b: the Inbox (about 2 days)

| Task | Files |
| --- | --- |
| Inbox panel: sections, `uniform_list`, one-line rows with truncation, `Scope::All`, j/k/Enter/Space/←/→, `/` | new `src/panels/inbox.rs`; register in `src/panels/mod.rs` and `layout.rs::register_panels` |
| Repository on rows from the 3008 cwd, or the spawn cwd, walked up to a valid `.git` | `src/panels/inbox.rs` |
| Ctrl+Shift+I; singleton Inbox; New session (profile × directory) | `src/workspace/mod.rs`; `src/actions.rs`; `src/picker.rs` |

**Acceptance:**

- [ ] With 10 real or scripted agents, every agent is visible without expanding anything, in stable order, with no focus change or tab reordering. Enter on a row reveals a collapsed area and focuses the session.

### Phase 1c: polish the loop (about 2 days)

- Jump-back history (Ctrl+Shift+Alt+A); several Inbox instances with section filters; 1–9, `m`, `r` (with confirmation) and `x`.
- **20–30 scripted sessions:** each prints `printf '\e]7501;state=blocked:kind=permission:app=t\e\\'` and variants; rows land in the right sections in stable order.
- **Flood:** 20 sessions run `yes | head -c 50M` while the owner types in an editor. No dropped characters, no visible stall.
- Move `prototypes/gpui-trial` to `app/` and update doc paths, now that nothing is in flight.

### Phase 2: review without opening VS Code (5–6 days)

This phase does not replace VS Code for everything: there is no repository-wide search yet (Phase 3).

| Task | Files |
| --- | --- |
| `Repos` global **beside** the Explorer's `GitState`: registry, snapshots, classification, scheduler, pool, `Scope`. The Explorer moves onto it in Phase 3 | new `src/repos/mod.rs` |
| Discovery with validity check, budget, re-run on each sweep | new `src/repos/discover.rs` |
| Porcelain v2 parser (branch, ab, stash, `u`, submodule); dirty-path `(size, mtime)` | new `src/repos/status.rs` |
| Fingerprint poll; sweep timer; full sweep on agent transitions (1 per 10 s); no-remote rule | new `src/repos/poll.rs` |
| `tcgetpgrp(pty.file())`, then `/proc/<pid>/{cwd,comm}`, as the cwd fallback when 3008 is absent. `Pty::file()` exists on Unix [read: alacritty `tty/unix.rs`] | new `src/sessions/procinfo.rs` |
| Document change tracking, before/after counts, conflict and deleted rows, refresh on save and reload | `src/documents.rs` |
| Diff targets `Head` (default), `Staged`, `Unstaged`, `Range { base }`, `Untracked`; deleted files as diff-only view | `src/panels/file/git.rs`; `src/panels/file.rs`; `OpenFile` in `src/actions.rs` |
| Repos and Changed files sections; agent badges; commits list for ahead and local-only rows | `src/panels/inbox.rs`; `src/repos/mod.rs` |
| Claude `--session-id` launch and `--resume` restore; Codex `resume --last` | `src/sessions/terminal.rs`; `src/workspace/layout.rs` |
| Inline "Add `> Decision:` below" and checkbox toggles in Preview | `src/panels/file/preview.rs`; `src/panels/file.rs` |

**Acceptance:**

- [ ] **Home machine.** `~/src` lists exactly the repositories with non-empty porcelain v2 output, or that are ahead or unpushed with a remote. The empty `~/src/.git` does not stop discovery.
- [ ] **Work machine.** The first sweep over about 200 repositories finishes in under 5 s on a cold cache. Clean repositories never appear; slow ones are flagged. **Record the numbers**; cold cost is the main unknown.
- [ ] **Fixture** (`make_fixture.py`): all 12 dirty scenarios appear; the touched-but-unchanged, behind-only and stash-only repositories do not.
- [ ] **Agent round trip.** An agent in X edits X and sibling Y, then finishes its turn. Within 3 s (the done transition's full sweep), both are listed. Enter focuses the file panel in Diff against HEAD.
- [ ] **Agent commits.** An agent commits on a branch with no upstream. The row shows `↑N local`; expanding it lists the commits; a file opens as a range diff.
- [ ] **Commit and push.** `git commit` in a terminal updates the row within 5 s. `git push` from a Scryne terminal clears `↑N` within 3 s; from outside, within one sweep.
- [ ] **Open-file change.** An agent changes an open, clean, background file: the tab gets a blue dot and a Changed files row appears. A dirty buffer gets a red row and loses no text.
- [ ] **Resume and decide.** Quit with two Claude sessions and relaunch: each resumes its own conversation. Add a decision below a table from Preview: `git diff` shows only the inserted lines.
- [ ] **No new inotify watches** beyond the Explorer's. **No `.git/index` write** by Scryne with `refresh_index: "manual"` (compare mtimes).

### Phase 3: items picked by daily pain

Each item is independent.

| Item | Days | Acceptance |
| --- | --- | --- |
| a. Terminal path and URL links: Ctrl-click `src/foo.rs:42`, resolved against the cwd, opens or focuses the panel at that line | 1–2 | Paths in agent output open the existing panel |
| b. `scryne` CLI, ingest-only socket, hook installer with diff and clean removal | 2 | A permission row shows the tool name; hook plus 7501 for one event make one bump; removal restores the file byte for byte |
| c. Viewed fingerprints; turn-scoped "changed N files" | 1–2 | Mark viewed; the agent edits the file again; ✓ drops |
| d. Styled source mode (range decorations); double-click Preview to Source | 1–2 | `git diff` empty after opening and saving an unedited file |
| e. Repository text search through `rg` | 1 | Search the focused panel's repository |
| f. Quick open in a repository (`git ls-files`, no indexing) | 0.5 | Ctrl+P in the focused panel's repository |
| g. Config live reload, schema, key overrides, external hooks | 1 | A bad save keeps the last good config and shows a row |
| h. In-app toasts | 0.5 | Only for off-screen sessions |
| i. Index refresh, one click and `auto` | 0.5 | A 300 ms repository drops to about 2 ms |
| j. Scrollback search on `RegexSearch` | 1 | Find text in a long agent transcript |
| k. Explorer reads `Repos` instead of its own `GitState` | 0.5–1 | One status caller per repository |
| l. Scratch documents survive restart ([brainstorm](brainstorm.md)) | 1 | An untitled buffer is back after quit and relaunch |

### Phase 4: projects (when the owner asks)

An app-owned `projects.json` (config can only seed it); `Scope::Project(id)` everywhere; group by project, then repository; the Home project and self-hiding rail; per-project layout presets. Separate `DockArea`s per project only if a spike shows several work in one window. Nothing from Phases 1–3 changes shape, because every list already takes a `Scope`.

**Not in the MVP:** stage, commit or discard UI and hunk staging; the block-swap Markdown editor (unless question 1 says otherwise); inotify metadata watches; macOS cwd probing and a Windows build; a supervisor that keeps agents alive after Scryne quits; Lua and gpui-shell; Zed crates.

## 11. Risks

| Risk | Mitigation |
| --- | --- |
| Claude's `blocked` report has never been observed | Phase 0 probe; hooks move earlier if it is missing |
| OSC 7501 was proposed 2026-10-06; its grammar may change | Strict parser; the source is always labelled; BEL, patterns and hooks as fallbacks |
| The 7501 reply could lose to DA1 in practice despite the reading | First Phase 1a check. If it fails, write straight to the PTY writer from inside `read()` |
| tmux in front of agents hides 7501 | Socket and hooks still work; question 3 |
| Work machines run older or centrally managed agents [unverified] | BEL and patterns now, hooks in Phase 3; the row says "no status support" |
| Cold-disk `git status` at work is unmeasured; a stale stat cache made two repositories 100–200× slower [measured] | Rows fill progressively; "slow" flag; one-click index refresh; configurable sweep |
| gpui-kit releases about weekly with exact pins | Stay on 0.8.1; vendor any GPUI-dependent crate at a known-good commit |
| Attention noise with 30 agents | Stable order, dedupe, mutes, shells fold, done becomes idle once read |
| `/proc` process info is Linux-only; OSC 3008 is Ubuntu/systemd-specific | 7501 `app=`, 3008, then OSC 7/133 elsewhere; macOS later |

## 12. What was checked for this document

**Read in the prototype at `d3086e9`:** `attention.rs`, `lib.rs`, `actions.rs`, `panels/mod.rs`, `sessions/terminal.rs` (`ShellSpec`, `Listener`, `WatchReader`, `LineWatcher`, `spawn_with_id`, `next_id`), `workspace/mod.rs` (`build_default_layout`, `area_name`, `on_toggle_explorer`, key bindings, dock sizes), `workspace/layout.rs` (`LayoutFile`), `panels/explorer/mod.rs` (`key`), `panels/terminal/mod.rs` (attention clearing), `panels/file/git.rs::diff_file`, `theme.rs` and `skin.rs` (`ScrollbarMode::Always`, `PanelStyle::TabBar`), `Cargo.toml` (edition 2024, tree-sitter features), and the `d3086e9` commit.

**Read in the cargo registry and system:** gpui-base 0.8.1 `dock/tab_group.rs` (`draggable`, `is_last_panel`); gpui-pre 0.3.10 `app.rs` (system notifications) and `window.rs` (`set_window_title`); gpui-pre-linux 0.3.10 Wayland `request_attention`; alacritty_terminal 0.26.0 `event_loop.rs` and `tty/unix.rs` (env handling); `/etc/profile.d/80-systemd-osc-context.sh` (emits OSC 3008). Presence of `schemars` 1.2.3, `serde_json_lenient` 0.2.4 and `libc`; `jsonc-parser` is absent.

**Ran on this machine:** `gsettings` for IBus and GNOME key bindings; `claude --help` (2.1.314); `codex resume --help` (0.147.0); `XDG_SESSION_TYPE`; `env` for the `CLAUDE_*` names a parent session exports.

**Taken from this round's research and review, with their own evidence:** all timings and watch counts, agent behaviour, licence counts, crate resolution, gpui-base `decorations.rs`, the OSC 3008 and OSC 7/133 shell run under `script`, and the 61/64 trial result after `d3086e9`.

**Not done:** nothing was built or run in Scryne for this document. All module names, keys, thresholds and estimates are proposals.

## 13. Open questions for the owner

1. **Markdown default.** Is Source plus Preview, with inline "Add decision" and checkbox edits in Preview (Phase 2) and styled source (Phase 3), enough for daily use? Or is the 3–6 week editable rendered editor needed sooner?
2. **Agents outside Scryne.** Should user-level hooks also report agents running in VS Code, Claude Desktop or other terminals, as read-only "external · cwd" rows with no focus target? If not, the Inbox is complete only once agents move into Scryne.
3. **Agents and quitting.** Is "warn on quit, resume Claude by session id, restore other agents as a shell" acceptable? The alternative is keeping agents alive while Scryne is closed: a background supervisor, or tmux. tmux would hide OSC 7501 and `terminalSequence`, leaving only hooks and the socket.
4. **Work machine.** What OS, and are agents launched directly or through Docker or devbox? macOS means a first macOS build and `proc_pidinfo`. A launcher means `/proc` reports the launcher's cwd, so profiles need the repository and possibly a path mapping. OSC 7501 works either way.
5. **What counts as review.** Should untracked files and unpushed commits both count by default, with per-repository mutes? At home agents commit on branches; at work it may be noise.
6. **Hook installation.** In Phase 3, may Scryne offer to edit `~/.claude/settings.json` and `~/.codex/hooks.json`, always showing a diff first and offering one-click removal? Or only show snippets to paste?
7. **Zed crates.** Confirm "no Zed crates and no code adapted from Zed" for now, to keep the closed-source option. A GPL phase would allow Zed's `git` crate and freer reading of its terminal code, at the cost of that option.
8. **Projects later.** Once Phases 1–2 are in use, are filters (an Inbox scoped to a project) enough, or does each project need its own saved layout? The second needs a spike on several `DockArea`s in one window.

## Appendix: review notes

The draft was revised against a critique. Every critique fix was applied. These were adjusted:

- **A1 (Markdown).** The critique says the draft overrode a recorded owner decision. [decisions](decisions.md) also records that the owner accepted source plus preview to trial GPUI, so the requirement was relaxed, not overridden. The fix was still applied: it is question 1, and the inline "Add decision" moved to Phase 2.
- **B1 (environment).** Applied: scrub at startup, only when started with `CLAUDECODE` set, no wildcard. The critique's three-name list is kept as the minimum, but a parent Claude Code session here exports about 30 `CLAUDE_*` names, including its session id [ran]. Phase 0 checks which matter and makes the list configurable.
- **B13 (Inbox width).** The critique offered three options. This document picks a 340 px left dock plus a truncation order, keeping one-line rows and `uniform_list`.
- **D3 (Shift+Enter).** Applied with `ESC CR` as default, but marked [unverified] and tested against LF (Zed's choice) in Phase 0.
- **D4 (directory move).** Done in Phase 1c, the first point after Phase 1.
- **B3 (Codex hooks).** The research snippet has no `Interrupt`; the critique adds it. Included, with a 1 s timeout.
